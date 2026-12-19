//! IRC for the Chat card app: messages (RFC 1459 / 2812, IRCv3 tags skipped), what the user
//! types (`/join`, `/me`, ...), and a session: its windows (the server, each channel, each
//! private talk) with their lines, topics and people, and what to send back. No device calls,
//! so it is tested on the PC; the app moves the bytes.
//!
//! The networks the user keeps are `networks.txt` in the app's folder:
//!
//! ```text
//! == Libera
//! host irc.libera.chat
//! port 6697
//! tls yes
//! nick ray
//! name Almanac user
//! identify yes
//! join #almanac #help
//! ```
//!
//! `identify yes`: the NickServ password is asked when connecting (kept only while Chat runs);
//! `identify sasl` signs in with SASL PLAIN instead (account = the nick). `trust yes`: the
//! server's own certificate is trusted on first use. `ignore a b`: people whose messages are
//! not shown. Unknown lines are kept.
#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

#[cfg(test)]
mod tests;

pub use days::{clock, iso};

/// Lines a window keeps.
pub const LINES_MAX: usize = 300;
/// The longest line sent, before its CR LF (IRC's limit is 512 with them).
pub const SEND_MAX: usize = 510;

// ---- Messages ----

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Message {
    /// "nick!user@host" or a server's name, without the ':'.
    pub prefix: String,
    /// Upper case: "PRIVMSG", "001"...
    pub command: String,
    pub params: Vec<String>,
}

impl Message {
    pub fn parse(line: &str) -> Option<Message> {
        let mut rest = line.trim_end_matches(['\r', '\n']);
        if rest.starts_with('@') {
            rest = rest.split_once(' ').map_or("", |(_, r)| r);
        }
        rest = rest.trim_start_matches(' ');
        let mut m = Message::default();
        if let Some(r) = rest.strip_prefix(':') {
            let (p, r) = r.split_once(' ')?;
            m.prefix = p.to_string();
            rest = r.trim_start_matches(' ');
        }
        let (cmd, mut r) = rest.split_once(' ').unwrap_or((rest, ""));
        if cmd.is_empty() {
            return None;
        }
        m.command = cmd.to_ascii_uppercase();
        loop {
            r = r.trim_start_matches(' ');
            if r.is_empty() {
                break;
            }
            if let Some(t) = r.strip_prefix(':') {
                m.params.push(t.to_string());
                break;
            }
            let (p, more) = r.split_once(' ').unwrap_or((r, ""));
            m.params.push(p.to_string());
            r = more;
        }
        Some(m)
    }

    /// The nick in the prefix ("" for a server's).
    pub fn nick(&self) -> &str {
        match self.prefix.split_once('!') {
            Some((n, _)) => n,
            None if self.prefix.contains('.') => "",
            None => &self.prefix,
        }
    }

    pub fn param(&self, i: usize) -> &str {
        self.params.get(i).map_or("", |s| s.as_str())
    }
}

/// A command line: the last parameter after ':' when it has to be.
pub fn line(command: &str, params: &[&str]) -> String {
    let mut s = String::from(command);
    for (i, p) in params.iter().enumerate() {
        s.push(' ');
        let last = i + 1 == params.len();
        // text (a message, a reason, a topic, a real name) always after ':'
        let text = matches!(command, "QUIT" | "AWAY") || (i > 0 && matches!(command, "PRIVMSG" | "NOTICE" | "PART" | "TOPIC" | "USER" | "KICK"));
        if last && (text || p.is_empty() || p.contains(' ') || p.starts_with(':')) {
            s.push(':');
        }
        let clean: String = p.chars().filter(|c| *c != '\r' && *c != '\n').collect();
        s.push_str(&clean);
    }
    s
}

/// Text without mIRC's colours and styles (bold, italics, underline, reverse, reset).
pub fn strip_formatting(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '\x02' | '\x1d' | '\x1f' | '\x16' | '\x0f' | '\x1e' | '\x11' => {}
            '\x03' => {
                // up to two digits, then a comma and up to two more
                for _ in 0..2 {
                    if it.peek().is_some_and(|d| d.is_ascii_digit()) {
                        it.next();
                    }
                }
                let mut look = it.clone();
                if look.next() == Some(',') && look.peek().is_some_and(|d| d.is_ascii_digit()) {
                    it.next();
                    for _ in 0..2 {
                        if it.peek().is_some_and(|d| d.is_ascii_digit()) {
                            it.next();
                        }
                    }
                }
            }
            c if (c as u32) < 0x20 => {}
            c => out.push(c),
        }
    }
    out
}

pub fn is_channel(name: &str) -> bool {
    name.starts_with(['#', '&', '+', '!'])
}

/// IRC's case: ASCII, with {}|^ the lower case of []\~.
pub fn irc_lower(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '[' => '{',
            ']' => '}',
            '\\' => '|',
            '~' => '^',
            c => c.to_ascii_lowercase(),
        })
        .collect()
}

pub fn same_name(a: &str, b: &str) -> bool {
    irc_lower(a) == irc_lower(b)
}

/// Whether `text` names `nick` as a word of its own.
pub fn mentions(text: &str, nick: &str) -> bool {
    if nick.is_empty() {
        return false;
    }
    let t = irc_lower(text);
    let n = irc_lower(nick);
    let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || "_-[]{}\\|^`".contains(c));
    let mut from = 0;
    while let Some(k) = t[from..].find(&n) {
        let at = from + k;
        let before = t[..at].chars().next_back();
        let after = t[at + n.len()..].chars().next();
        if !word(before) && !word(after) {
            return true;
        }
        from = at + n.len().max(1);
    }
    false
}

// ---- What the user types ----

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Input {
    Say(String),
    Me(String),
    Join(String, Option<String>),
    /// The window's channel when None.
    Part(Option<String>, String),
    Msg(String, String),
    Query(String),
    Nick(String),
    /// Ask (None) or set the topic.
    Topic(Option<String>),
    Whois(String),
    Names,
    List,
    Quit(String),
    /// Closes the window (parting a channel).
    Close,
    Raw(String),
    /// Lists the ignored (None), or ignores someone.
    Ignore(Option<String>),
    Unignore(String),
    /// Away with a reason, or back (None).
    Away(Option<String>),
    Help,
    /// Why it was not understood.
    Bad(String),
}

/// What the user typed in a window. "//text" says "/text".
pub fn parse_input(text: &str) -> Option<Input> {
    let t = text.trim_end_matches(['\r', '\n']);
    if t.trim().is_empty() {
        return None;
    }
    let Some(cmd) = t.strip_prefix('/') else { return Some(Input::Say(t.to_string())) };
    if cmd.starts_with('/') {
        return Some(Input::Say(cmd.to_string()));
    }
    let (name, rest) = cmd.split_once(' ').unwrap_or((cmd, ""));
    let rest = rest.trim();
    let word = |r: &str| -> (String, String) {
        let (a, b) = r.split_once(' ').unwrap_or((r, ""));
        (a.to_string(), b.trim().to_string())
    };
    let need = |what: &str| Input::Bad(format!("/{} {}", name.to_ascii_lowercase(), what));
    Some(match name.to_ascii_lowercase().as_str() {
        "me" if !rest.is_empty() => Input::Me(rest.to_string()),
        "me" => need("what you do"),
        "join" | "j" if !rest.is_empty() => {
            let (c, key) = word(rest);
            let c = if is_channel(&c) { c } else { format!("#{}", c) };
            Input::Join(c, if key.is_empty() { None } else { Some(key) })
        }
        "join" | "j" => need("#channel"),
        "part" | "leave" => {
            let (c, why) = word(rest);
            if is_channel(&c) {
                Input::Part(Some(c), why)
            } else {
                Input::Part(None, rest.to_string())
            }
        }
        "msg" | "query" | "q" if rest.is_empty() => need("nick"),
        "msg" => {
            let (who, said) = word(rest);
            if said.is_empty() {
                Input::Query(who)
            } else {
                Input::Msg(who, said)
            }
        }
        "query" | "q" => Input::Query(word(rest).0),
        "nick" if !rest.is_empty() && !rest.contains(' ') => Input::Nick(rest.to_string()),
        "nick" => need("new-nick"),
        "topic" => Input::Topic(if rest.is_empty() { None } else { Some(rest.to_string()) }),
        "whois" | "wi" if !rest.is_empty() => Input::Whois(word(rest).0),
        "whois" | "wi" => need("nick"),
        "names" => Input::Names,
        "list" => Input::List,
        "quit" | "disconnect" => Input::Quit(rest.to_string()),
        "close" => Input::Close,
        "ignore" => Input::Ignore(if rest.is_empty() { None } else { Some(word(rest).0) }),
        "unignore" if !rest.is_empty() => Input::Unignore(word(rest).0),
        "unignore" => need("nick"),
        "away" => Input::Away(if rest.is_empty() { None } else { Some(rest.to_string()) }),
        "back" => Input::Away(None),
        "quote" | "raw" if !rest.is_empty() => Input::Raw(rest.to_string()),
        "quote" | "raw" => need("command"),
        "help" | "?" => Input::Help,
        other => Input::Bad(format!("No /{} here: see /help", other)),
    })
}

pub const HELP: &str = "/join #channel, /part, /me does, /msg nick text, /query nick, /nick new, /topic text, /whois nick, /names, /list, /away why, /back, /ignore nick, /unignore nick, /close, /quote LINE, /quit";

// ---- A session ----

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WinKind {
    Server,
    Channel,
    Private,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    /// Someone's message (own: the user's).
    Said { nick: String, own: bool },
    /// "/me": `* nick does`.
    Did { nick: String },
    Notice { nick: String },
    /// Joins, parts, topics, the server's words.
    Info,
    Problem,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// Minutes after midnight.
    pub minute: i32,
    pub what: What,
    pub text: String,
    /// It names the user.
    pub mention: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Window {
    pub name: String,
    pub kind: WinKind,
    pub lines: Vec<Line>,
    /// Lines that came while it was not shown.
    pub unread: usize,
    pub mentioned: bool,
    pub topic: String,
    /// People in a channel, with their mode marks ("@alice").
    pub people: Vec<String>,
    /// In a channel (or able to talk to a private one).
    pub joined: bool,
    /// Lines ever added (more than `lines` holds once old ones go), for logging.
    pub added: usize,
    /// Where the lines not yet seen start (counted as `added`), shown as a mark until the
    /// user leaves the window.
    pub marker: Option<usize>,
    /// A NAMES reply is coming in: the list starts again.
    names_fresh: bool,
}

impl Window {
    fn new(name: &str, kind: WinKind) -> Window {
        Window {
            name: name.to_string(),
            kind,
            lines: Vec::new(),
            unread: 0,
            mentioned: false,
            topic: String::new(),
            people: Vec::new(),
            joined: kind != WinKind::Channel,
            added: 0,
            marker: None,
            names_fresh: true,
        }
    }

    /// A person's nick without the mode mark.
    pub fn person_nick(p: &str) -> &str {
        p.trim_start_matches(['@', '+', '%', '&', '~'])
    }

    fn has_person(&self, nick: &str) -> Option<usize> {
        self.people.iter().position(|p| same_name(Window::person_nick(p), nick))
    }

    fn sort_people(&mut self) {
        let rank = |p: &str| match p.chars().next() {
            Some('~') => 0,
            Some('&') => 1,
            Some('@') => 2,
            Some('%') => 3,
            Some('+') => 4,
            _ => 5,
        };
        self.people.sort_by_cached_key(|p| (rank(p), irc_lower(Window::person_nick(p))));
    }
}

/// What the app is to do after a message or the user's typing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// A line for the server.
    Send(String),
    /// Someone named the user or wrote to them: (window, from, text).
    Alert(String, String, String),
    /// Registration is done: the network's channels can be joined.
    Welcomed,
    /// The server is closing the link.
    Closing(String),
    /// SASL may go on: send `sasl_plain`'s lines.
    SaslReady,
    /// A channel list came: (name, people, topic), the busiest first.
    Channels(Vec<(String, u32, String)>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    pub nick: String,
    /// The nick asked for; "_" added while it is taken.
    wanted: String,
    pub welcomed: bool,
    pub network: String,
    pub windows: Vec<Window>,
    /// The window shown: lines there are not unread.
    pub shown: usize,
    /// The minute now (the app sets it before each call).
    pub minute: i32,
    /// People whose messages are not shown (nicks).
    pub ignore: Vec<String>,
    /// Signing in with SASL: the capability talk is under way.
    sasl: bool,
    /// A channel list coming in.
    listing: Vec<(String, u32, String)>,
    pub away: bool,
}

impl Session {
    pub fn new(network: &str, nick: &str) -> Session {
        Session {
            nick: nick.to_string(),
            wanted: nick.to_string(),
            welcomed: false,
            network: network.to_string(),
            windows: alloc::vec![Window::new(network, WinKind::Server)],
            shown: 0,
            minute: 0,
            ignore: Vec::new(),
            sasl: false,
            listing: Vec::new(),
            away: false,
        }
    }

    pub fn ignored(&self, nick: &str) -> bool {
        self.ignore.iter().any(|n| same_name(n, nick))
    }

    /// Starting again on the same network after the connection was lost: the windows and
    /// their lines stay; the channels' names are returned, to join again once welcomed.
    pub fn restart(&mut self) -> Vec<String> {
        self.welcomed = false;
        self.away = false;
        self.nick = self.wanted.clone();
        let mut chans = Vec::new();
        for w in self.windows.iter_mut() {
            if w.kind == WinKind::Channel {
                if w.joined {
                    chans.push(w.name.clone());
                }
                w.joined = false;
                w.people.clear();
                w.names_fresh = true;
            }
        }
        chans
    }

    /// The lines that start the connection; with `sasl`, the capability talk first (the
    /// server waits for its end before welcoming).
    pub fn register(&mut self, real_name: &str, sasl: bool) -> Vec<String> {
        let user = user_name(&self.wanted);
        let real = if real_name.trim().is_empty() { "Almanac user" } else { real_name.trim() };
        self.sasl = sasl;
        let mut out = Vec::new();
        if sasl {
            out.push("CAP LS 302".to_string());
        }
        out.push(line("NICK", &[&self.wanted]));
        out.push(line("USER", &[&user, "0", "*", real]));
        out
    }

    pub fn find(&self, name: &str) -> Option<usize> {
        self.windows.iter().position(|w| same_name(&w.name, name))
    }

    /// The window for `name`, made if there is none.
    pub fn window(&mut self, name: &str, kind: WinKind) -> usize {
        if let Some(i) = self.find(name) {
            return i;
        }
        self.windows.push(Window::new(name, kind));
        self.windows.len() - 1
    }

    pub fn show(&mut self, i: usize) {
        if i < self.windows.len() {
            if i != self.shown && self.shown < self.windows.len() {
                self.windows[self.shown].marker = None; // left: what was new is seen
            }
            self.shown = i;
            self.windows[i].unread = 0;
            self.windows[i].mentioned = false;
        }
    }

    /// Closes a window (not the server's); the shown one moves left.
    pub fn close(&mut self, i: usize) {
        if i == 0 || i >= self.windows.len() {
            return;
        }
        self.windows.remove(i);
        if self.shown >= i {
            self.shown = self.shown.saturating_sub(1);
            self.windows[self.shown].unread = 0;
            self.windows[self.shown].mentioned = false;
        }
    }

    pub fn add(&mut self, i: usize, what: What, text: &str) {
        let text = strip_formatting(text);
        let mention = match &what {
            What::Said { own: false, .. } | What::Did { .. } | What::Notice { .. } => mentions(&text, &self.nick),
            _ => false,
        };
        let minute = self.minute;
        let shown = self.shown;
        let w = &mut self.windows[i];
        if i != shown && w.marker.is_none() {
            w.marker = Some(w.added);
        }
        w.lines.push(Line { minute, what, text, mention });
        w.added += 1;
        if w.lines.len() > LINES_MAX {
            w.lines.remove(0);
        }
        if i != shown {
            w.unread += 1;
            w.mentioned |= mention;
        }
    }

    fn info(&mut self, i: usize, text: &str) {
        self.add(i, What::Info, text);
    }

    /// The user's typing in window `i`: lines for the server, or why not.
    pub fn input(&mut self, i: usize, text: &str) -> Result<Vec<String>, String> {
        let Some(inp) = parse_input(text) else { return Ok(Vec::new()) };
        let kind = self.windows[i].kind;
        let here = self.windows[i].name.clone();
        let mut out = Vec::new();
        match inp {
            Input::Say(t) | Input::Me(t) if kind == WinKind::Server => {
                let _ = t;
                return Err("Join a channel to talk: /join #channel".to_string());
            }
            Input::Say(t) => {
                for piece in split_text(&t, SEND_MAX - 12 - here.len()) {
                    out.push(line("PRIVMSG", &[&here, &piece]));
                    let nick = self.nick.clone();
                    self.add(i, What::Said { nick, own: true }, &piece);
                }
            }
            Input::Me(t) => {
                out.push(line("PRIVMSG", &[&here, &format!("\x01ACTION {}\x01", t)]));
                let nick = self.nick.clone();
                self.add(i, What::Did { nick }, &t);
            }
            Input::Join(c, key) => match key {
                Some(k) => out.push(line("JOIN", &[&c, &k])),
                None => out.push(line("JOIN", &[&c])),
            },
            Input::Part(c, why) => {
                let c = match c {
                    Some(c) => c,
                    None if kind == WinKind::Channel => here,
                    None => return Err("Not in a channel: /part #channel".to_string()),
                };
                out.push(if why.is_empty() { line("PART", &[&c]) } else { line("PART", &[&c, &why]) });
            }
            Input::Msg(who, t) => {
                out.push(line("PRIVMSG", &[&who, &t]));
                let k = if is_channel(&who) { WinKind::Channel } else { WinKind::Private };
                let w = self.window(&who, k);
                let nick = self.nick.clone();
                self.add(w, What::Said { nick, own: true }, &t);
            }
            Input::Query(who) => {
                if is_channel(&who) {
                    return Err("/query is for a person: /join #channel".to_string());
                }
                let w = self.window(&who, WinKind::Private);
                self.show(w);
            }
            Input::Nick(n) => {
                self.wanted = n.clone();
                out.push(line("NICK", &[&n]));
            }
            Input::Topic(t) => {
                if kind != WinKind::Channel {
                    return Err("Only a channel has a topic.".to_string());
                }
                match t {
                    Some(t) => out.push(line("TOPIC", &[&here, &t])),
                    None => {
                        let topic = self.windows[i].topic.clone();
                        let t = if topic.is_empty() { "No topic is set.".to_string() } else { format!("Topic: {}", topic) };
                        self.info(i, &t);
                    }
                }
            }
            Input::Whois(n) => out.push(line("WHOIS", &[&n])),
            Input::Names => {
                if kind != WinKind::Channel {
                    return Err("Only a channel has people in it.".to_string());
                }
                out.push(line("NAMES", &[&here]));
            }
            Input::List => out.push("LIST".to_string()),
            Input::Quit(why) => {
                out.push(if why.is_empty() { "QUIT :Leaving".to_string() } else { line("QUIT", &[&why]) });
            }
            Input::Close => {
                if kind == WinKind::Channel && self.windows[i].joined {
                    out.push(line("PART", &[&here]));
                }
                self.close(i);
            }
            Input::Raw(l) => out.push(l),
            Input::Ignore(None) => {
                let t = if self.ignore.is_empty() {
                    "Nobody is ignored.".to_string()
                } else {
                    format!("Ignored: {}", self.ignore.join(", "))
                };
                self.info(i, &t);
            }
            Input::Ignore(Some(n)) => {
                if same_name(&n, &self.nick) {
                    return Err("That is you.".to_string());
                }
                if !self.ignored(&n) {
                    self.ignore.push(n.clone());
                }
                self.info(i, &format!("Ignoring {}: /unignore {} undoes it", n, n));
            }
            Input::Unignore(n) => {
                let before = self.ignore.len();
                self.ignore.retain(|x| !same_name(x, &n));
                if self.ignore.len() == before {
                    return Err(format!("{} is not ignored.", n));
                }
                self.info(i, &format!("{} is shown again", n));
            }
            Input::Away(why) => out.push(match why {
                Some(w) => line("AWAY", &[&w]),
                None => "AWAY".to_string(),
            }),
            Input::Help => self.info(i, HELP),
            Input::Bad(why) => return Err(why),
        }
        Ok(out)
    }

    /// A line from the server.
    pub fn handle(&mut self, raw: &str) -> Vec<Effect> {
        let mut fx = Vec::new();
        let Some(m) = Message::parse(raw) else { return fx };
        let from = m.nick().to_string();
        let me = same_name(&from, &self.nick);
        match m.command.as_str() {
            "PING" => fx.push(Effect::Send(line("PONG", &[m.param(0)]))),
            "CAP" => {
                let sub = m.param(1).to_ascii_uppercase();
                let caps = m.params.last().map_or("", |s| s.as_str());
                let more = m.param(2) == "*"; // a list in several lines
                match sub.as_str() {
                    "LS" if self.sasl && !more => {
                        if caps.split(' ').any(|c| c == "sasl" || c.starts_with("sasl=")) {
                            fx.push(Effect::Send("CAP REQ :sasl".to_string()));
                        } else {
                            self.sasl = false;
                            self.add(0, What::Problem, "This server does not offer SASL sign-in.");
                            fx.push(Effect::Send("CAP END".to_string()));
                        }
                    }
                    "ACK" if caps.split(' ').any(|c| c == "sasl") => fx.push(Effect::Send("AUTHENTICATE PLAIN".to_string())),
                    "NAK" => {
                        self.sasl = false;
                        self.add(0, What::Problem, "The server refused SASL sign-in.");
                        fx.push(Effect::Send("CAP END".to_string()));
                    }
                    _ => {}
                }
            }
            "AUTHENTICATE" => {
                if m.param(0) == "+" && self.sasl {
                    fx.push(Effect::SaslReady);
                }
            }
            "900" => {
                let t = m.params.last().cloned().unwrap_or_default();
                self.info(0, &t);
            }
            "903" | "907" => {
                self.sasl = false;
                fx.push(Effect::Send("CAP END".to_string()));
            }
            "902" | "904" | "905" | "906" => {
                self.sasl = false;
                self.add(0, What::Problem, "Signing in failed: is the password right?");
                fx.push(Effect::Send("CAP END".to_string()));
            }
            "305" => {
                self.away = false;
                self.info(0, "You are back");
            }
            "306" => {
                self.away = true;
                self.info(0, "You are away");
            }
            "301" => {
                // the person written to is away
                if let Some(i) = self.find(m.param(1)) {
                    let t = format!("{} is away: {}", m.param(1), m.param(2));
                    self.info(i, &t);
                }
            }
            "001" => {
                self.nick = m.param(0).to_string();
                self.welcomed = true;
                let t = m.param(1).to_string();
                self.info(0, &t);
                fx.push(Effect::Welcomed);
            }
            "433" => {
                // the nick is taken: before the welcome, try another
                let taken = m.param(1).to_string();
                if !self.welcomed {
                    self.wanted = format!("{}_", taken);
                    fx.push(Effect::Send(line("NICK", &[&self.wanted])));
                }
                self.add(0, What::Problem, &format!("The nick {} is taken.", taken));
            }
            "332" => {
                let i = self.window(m.param(1), WinKind::Channel);
                self.windows[i].topic = strip_formatting(m.param(2));
                let t = format!("Topic: {}", self.windows[i].topic);
                self.info(i, &t);
            }
            "331" => {
                if let Some(i) = self.find(m.param(1)) {
                    self.windows[i].topic.clear();
                }
            }
            "353" => {
                let i = self.window(m.param(2), WinKind::Channel);
                let w = &mut self.windows[i];
                if w.names_fresh {
                    w.people.clear();
                    w.names_fresh = false;
                }
                for p in m.param(3).split_whitespace() {
                    if w.has_person(Window::person_nick(p)).is_none() {
                        w.people.push(p.to_string());
                    }
                }
            }
            "366" => {
                if let Some(i) = self.find(m.param(1)) {
                    let w = &mut self.windows[i];
                    w.names_fresh = true;
                    w.sort_people();
                    let n = w.people.len();
                    let t = format!("{} here", if n == 1 { "1 person".to_string() } else { format!("{} people", n) });
                    self.info(i, &t);
                }
            }
            "JOIN" => {
                let c = m.param(0).to_string();
                let new = self.find(&c).is_none();
                let i = self.window(&c, WinKind::Channel);
                if me {
                    self.windows[i].joined = true;
                    self.windows[i].people.clear();
                    self.windows[i].names_fresh = true;
                    if new {
                        self.show(i); // a channel joined again (reconnecting) is not jumped to
                    }
                    self.info(i, &format!("You joined {}", c));
                } else {
                    if self.windows[i].has_person(&from).is_none() {
                        self.windows[i].people.push(from.clone());
                        self.windows[i].sort_people();
                    }
                    self.info(i, &format!("{} joined", from));
                }
            }
            "PART" => {
                if let Some(i) = self.find(m.param(0)) {
                    let why = m.param(1);
                    if me {
                        self.windows[i].joined = false;
                        self.windows[i].people.clear();
                        self.info(i, "You left");
                    } else {
                        if let Some(k) = self.windows[i].has_person(&from) {
                            self.windows[i].people.remove(k);
                        }
                        let t = if why.is_empty() { format!("{} left", from) } else { format!("{} left ({})", from, why) };
                        self.info(i, &t);
                    }
                }
            }
            "KICK" => {
                if let Some(i) = self.find(m.param(0)) {
                    let who = m.param(1).to_string();
                    if same_name(&who, &self.nick) {
                        self.windows[i].joined = false;
                        self.windows[i].people.clear();
                        let t = format!("{} put you out: {}", from, m.param(2));
                        self.add(i, What::Problem, &t);
                    } else {
                        if let Some(k) = self.windows[i].has_person(&who) {
                            self.windows[i].people.remove(k);
                        }
                        self.info(i, &format!("{} put {} out", from, who));
                    }
                }
            }
            "QUIT" => {
                let why = m.param(0).to_string();
                for i in 0..self.windows.len() {
                    let w = &mut self.windows[i];
                    let was = match w.kind {
                        WinKind::Channel => w.has_person(&from).map(|k| w.people.remove(k)).is_some(),
                        WinKind::Private => same_name(&w.name, &from),
                        WinKind::Server => false,
                    };
                    if was {
                        let t = if why.is_empty() { format!("{} quit", from) } else { format!("{} quit ({})", from, why) };
                        self.info(i, &t);
                    }
                }
            }
            "NICK" => {
                let new = m.param(0).to_string();
                if me {
                    self.nick = new.clone();
                    self.wanted = new.clone();
                }
                for i in 0..self.windows.len() {
                    let w = &mut self.windows[i];
                    let was = match w.kind {
                        WinKind::Channel => match w.has_person(&from) {
                            Some(k) => {
                                let mark: String = w.people[k].chars().take_while(|c| "@+%&~".contains(*c)).collect();
                                w.people[k] = format!("{}{}", mark, new);
                                w.sort_people();
                                true
                            }
                            None => false,
                        },
                        WinKind::Private if same_name(&w.name, &from) => {
                            w.name = new.clone();
                            true
                        }
                        _ => false,
                    };
                    if was || (me && i == 0) {
                        let t = if me { format!("You are now {}", new) } else { format!("{} is now {}", from, new) };
                        self.info(i, &t);
                    }
                }
            }
            "TOPIC" => {
                let i = self.window(m.param(0), WinKind::Channel);
                self.windows[i].topic = strip_formatting(m.param(1));
                let t = format!("{} set the topic: {}", from, self.windows[i].topic);
                self.info(i, &t);
            }
            "PRIVMSG" | "NOTICE" => {
                let target = m.param(0);
                let text = m.param(1).to_string();
                let notice = m.command == "NOTICE";
                if !from.is_empty() && !me && self.ignored(&from) {
                    return fx;
                }
                // a server's notice, or one before registering, goes to the server window
                let i = if is_channel(target) {
                    self.window(target, WinKind::Channel)
                } else if from.is_empty() || (notice && !self.welcomed) || (notice && self.find(&from).is_none()) {
                    0
                } else {
                    self.window(&from, WinKind::Private)
                };
                if let Some(ctcp) = text.strip_prefix('\x01') {
                    let ctcp = ctcp.trim_end_matches('\x01');
                    let (verb, arg) = ctcp.split_once(' ').unwrap_or((ctcp, ""));
                    match verb.to_ascii_uppercase().as_str() {
                        "ACTION" => {
                            self.add(i, What::Did { nick: from.clone() }, arg);
                            self.alert_if(&mut fx, i, &from, arg, false);
                        }
                        "VERSION" if !notice => {
                            fx.push(Effect::Send(line("NOTICE", &[&from, "\x01VERSION Almanac Chat 1.0\x01"])));
                        }
                        "PING" if !notice => {
                            fx.push(Effect::Send(line("NOTICE", &[&from, &format!("\x01PING {}\x01", arg)])));
                        }
                        _ => {}
                    }
                    return fx;
                }
                let what = if notice { What::Notice { nick: from.clone() } } else { What::Said { nick: from.clone(), own: me } };
                let shown_from = if from.is_empty() { m.prefix.clone() } else { from.clone() };
                if from.is_empty() {
                    self.add(i, What::Notice { nick: shown_from }, &text);
                } else {
                    self.add(i, what, &text);
                    self.alert_if(&mut fx, i, &from, &text, notice);
                }
            }
            "ERROR" => {
                let t = m.param(0).to_string();
                self.add(0, What::Problem, &t);
                fx.push(Effect::Closing(t));
            }
            "MODE" | "PONG" | "002" | "003" | "004" | "005" | "250" | "251" | "252" | "253" | "254" | "255"
            | "265" | "266" | "366_" => {}
            "321" => self.listing.clear(),
            "322" => {
                if self.listing.len() < 2000 {
                    let n = m.param(2).parse().unwrap_or(0);
                    self.listing.push((m.param(1).to_string(), n, strip_formatting(m.param(3))));
                }
            }
            "323" => {
                let mut list = core::mem::take(&mut self.listing);
                list.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| irc_lower(&a.0).cmp(&irc_lower(&b.0))));
                fx.push(Effect::Channels(list));
            }
            "311" => {
                let t = format!("{} is {}@{} ({})", m.param(1), m.param(2), m.param(3), m.param(5));
                let i = self.shown;
                self.info(i, &t);
            }
            "318" | "376" | "375" => {}
            "372" => {
                let t = m.param(1).trim_start_matches("- ").to_string();
                self.info(0, &t);
            }
            c if c.len() == 3 && c.chars().all(|d| d.is_ascii_digit()) => {
                // other numerics: their text, problems (4xx, 5xx) marked
                let t = m.params.iter().skip(1).cloned().collect::<Vec<_>>().join(" ");
                let i = if c.starts_with('4') || c.starts_with('5') { self.shown } else { 0 };
                let what = if c.starts_with('4') || c.starts_with('5') { What::Problem } else { What::Info };
                self.add(i, what, &t);
            }
            _ => {}
        }
        fx
    }

    fn alert_if(&self, fx: &mut Vec<Effect>, i: usize, from: &str, text: &str, notice: bool) {
        let w = &self.windows[i];
        let private = w.kind == WinKind::Private && !notice;
        if same_name(from, &self.nick) {
            return;
        }
        if private || mentions(text, &self.nick) {
            fx.push(Effect::Alert(w.name.clone(), from.to_string(), strip_formatting(text)));
        }
    }
}

/// A user name from a nick: letters and digits only, at most 10.
pub fn user_name(nick: &str) -> String {
    let u: String = nick.chars().filter(|c| c.is_ascii_alphanumeric()).take(10).collect();
    if u.is_empty() {
        "almanac".to_string()
    } else {
        u.to_ascii_lowercase()
    }
}

/// Long text in pieces of at most `max` bytes, cut at spaces where it can be.
pub fn split_text(t: &str, max: usize) -> Vec<String> {
    let max = max.max(16);
    let mut out = Vec::new();
    let mut rest = t;
    while rest.len() > max {
        let mut cut = max;
        while !rest.is_char_boundary(cut) {
            cut -= 1;
        }
        if let Some(sp) = rest[..cut].rfind(' ') {
            if sp > max / 2 {
                cut = sp;
            }
        }
        out.push(rest[..cut].to_string());
        rest = rest[cut..].trim_start();
    }
    if !rest.is_empty() {
        out.push(rest.to_string());
    }
    out
}

/// SASL PLAIN's AUTHENTICATE lines for an account and password (400 bytes of Base64 a line;
/// "+" ends a payload that is a whole number of lines).
pub fn sasl_plain(account: &str, password: &str) -> Vec<String> {
    let mut raw = Vec::new();
    raw.extend_from_slice(account.as_bytes());
    raw.push(0);
    raw.extend_from_slice(account.as_bytes());
    raw.push(0);
    raw.extend_from_slice(password.as_bytes());
    let b = base64(&raw);
    let mut out: Vec<String> = b.as_bytes().chunks(400).map(|c| format!("AUTHENTICATE {}", core::str::from_utf8(c).unwrap_or(""))).collect();
    if b.len() % 400 == 0 {
        out.push("AUTHENTICATE +".to_string());
    }
    out
}

pub fn base64(data: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::new();
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            if k <= c.len() {
                s.push(A[(n >> (18 - 6 * k) & 63) as usize] as char);
            } else {
                s.push('=');
            }
        }
    }
    s
}

// ---- The networks kept ----

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Network {
    pub name: String,
    pub host: String,
    pub port: u16,
    pub tls: bool,
    pub nick: String,
    pub real_name: String,
    pub login: Login,
    /// The server's own certificate trusted on first use.
    pub trust: bool,
    pub join: Vec<String>,
    pub ignore: Vec<String>,
    pub other: Vec<String>,
}

/// How the user signs in to their account.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Login {
    None,
    NickServ,
    Sasl,
}

impl Default for Network {
    fn default() -> Network {
        Network {
            name: String::new(),
            host: String::new(),
            port: 6697,
            tls: true,
            nick: String::new(),
            real_name: String::new(),
            login: Login::None,
            trust: false,
            join: Vec::new(),
            ignore: Vec::new(),
            other: Vec::new(),
        }
    }
}

pub fn parse_networks(text: &str) -> Vec<Network> {
    let mut out: Vec<Network> = Vec::new();
    for raw in text.lines() {
        let l = raw.trim();
        if l.is_empty() || l.starts_with('#') && out.is_empty() {
            continue;
        }
        if let Some(name) = l.strip_prefix("==") {
            out.push(Network { name: name.trim().to_string(), ..Network::default() });
            continue;
        }
        let Some(n) = out.last_mut() else { continue };
        let (k, v) = l.split_once(' ').unwrap_or((l, ""));
        let v = v.trim();
        let yes = matches!(v, "yes" | "on" | "true" | "1");
        match k {
            "host" => n.host = v.to_string(),
            "port" => n.port = v.parse().unwrap_or(n.port),
            "tls" => n.tls = yes,
            "nick" => n.nick = v.to_string(),
            "name" => n.real_name = v.to_string(),
            "identify" => n.login = if v == "sasl" { Login::Sasl } else if yes { Login::NickServ } else { Login::None },
            "trust" => n.trust = yes,
            "join" => n.join = v.split_whitespace().map(|c| c.to_string()).collect(),
            "ignore" => n.ignore = v.split_whitespace().map(|c| c.to_string()).collect(),
            _ => n.other.push(raw.to_string()),
        }
    }
    out.retain(|n| !n.name.is_empty());
    out
}

pub fn networks_text(list: &[Network]) -> String {
    let mut s = String::from("# Chat networks (Almanac)\n");
    for n in list {
        s.push_str(&format!("\n== {}\nhost {}\nport {}\ntls {}\nnick {}\n", n.name, n.host, n.port, if n.tls { "yes" } else { "no" }, n.nick));
        if !n.real_name.is_empty() {
            s.push_str(&format!("name {}\n", n.real_name));
        }
        match n.login {
            Login::NickServ => s.push_str("identify yes\n"),
            Login::Sasl => s.push_str("identify sasl\n"),
            Login::None => {}
        }
        if n.trust {
            s.push_str("trust yes\n");
        }
        if !n.join.is_empty() {
            s.push_str(&format!("join {}\n", n.join.join(" ")));
        }
        if !n.ignore.is_empty() {
            s.push_str(&format!("ignore {}\n", n.ignore.join(" ")));
        }
        for o in &n.other {
            s.push_str(o);
            s.push('\n');
        }
    }
    s
}

// ---- Showing a window ----

/// Text with the text view's marks shown as they are.
pub fn escape(text: &str) -> String {
    let mut s = String::new();
    for c in text.chars() {
        if matches!(c, '\\' | '*' | '[' | ']' | '{' | '}' | '_' | '`') {
            s.push('\\');
        }
        s.push(c);
    }
    s
}

/// Where web addresses and channel names are in `text`: (start, end, target).
pub fn find_links(text: &str) -> Vec<(usize, usize, String)> {
    let mut out = Vec::new();
    let mut i = 0;
    let b = text.as_bytes();
    while i < b.len() {
        let rest = &text[i..];
        let start_ok = i == 0 || !b[i - 1].is_ascii_alphanumeric();
        let scheme = ["https://", "http://", "gemini://", "gopher://", "www."].iter().find(|p| rest.len() > p.len() && rest[..p.len()].eq_ignore_ascii_case(p)).copied();
        let chan = b[i] == b'#' && start_ok && rest.len() >= 2 && rest.as_bytes()[1].is_ascii_alphanumeric();
        if start_ok && (scheme.is_some() || chan) {
            let mut end = rest.find(|c: char| c.is_whitespace() || c == '<' || c == '>' || c == '"' || (chan && matches!(c, ',' | '\x07'))).unwrap_or(rest.len());
            // closing punctuation is the sentence's, and a ')' only when unmatched
            while end > 1 {
                let last = rest.as_bytes()[end - 1];
                let open = rest[..end].matches('(').count();
                let close = rest[..end].matches(')').count();
                if b".,;:!?'".contains(&last) || (last == b')' && close > open) {
                    end -= 1;
                } else {
                    break;
                }
            }
            let word = &rest[..end];
            let mut target = if scheme == Some("www.") { format!("https://{}", word) } else { word.to_string() };
            target = target.replace('(', "%28").replace(')', "%29");
            if (chan || word.len() > scheme.map_or(0, |p| p.len())) && target.len() <= 250 && end > 0 {
                out.push((i, i + end, target));
                i += end;
                continue;
            }
        }
        i += rest.chars().next().map_or(1, |c| c.len_utf8());
    }
    out
}

/// Text escaped, with its web addresses and channel names (but `here`) as links.
fn linked(text: &str, here: &str) -> String {
    let mut s = String::new();
    let mut at = 0;
    for (a, b, target) in find_links(text) {
        if same_name(&target, here) {
            continue;
        }
        s.push_str(&escape(&text[at..a]));
        let shown = escape(&text[a..b]).replace("](", "]\\(");
        s.push_str(&format!("[{}]({})", shown, target));
        at = b;
    }
    s.push_str(&escape(&text[at..]));
    s
}

/// A window's last `n` lines as the text view's Markdown, a line each (times small). Web
/// addresses and channel names are links; the lines not yet seen start under a mark.
pub fn render(w: &Window, n: usize, times: bool) -> String {
    let from = w.lines.len().saturating_sub(n);
    let first = w.added - w.lines.len(); // the count of the first line kept
    let mut out: Vec<String> = Vec::new();
    for (k, l) in w.lines.iter().enumerate().skip(from) {
        if w.marker == Some(first + k) && k > 0 {
            out.push("{r|**\\- new \\-**}".to_string());
        }
        let mut s = String::new();
        if times {
            s.push_str(&format!("{{s|{}}} ", clock(l.minute)));
        }
        let text = linked(&l.text, &w.name);
        match &l.what {
            What::Said { nick, .. } if l.mention => s.push_str(&format!("**{}: {}**", escape(nick), text)),
            What::Said { nick, .. } => s.push_str(&format!("**{}:** {}", escape(nick), text)),
            What::Did { nick } => s.push_str(&format!("{{i|* {} {}}}", escape(nick), text)),
            What::Notice { nick } => s.push_str(&format!("-{}- {}", escape(nick), text)),
            What::Info => s.push_str(&format!("{{s|{}}}", text)),
            What::Problem => s.push_str(&format!("{{r|! {}}}", text)),
        }
        // a line must not start like a block mark
        if !times && s.starts_with(['#', '>', '-', '+', ':']) || s.starts_with(|c: char| c.is_ascii_digit()) {
            s.insert(0, '\\');
        }
        out.push(s);
    }
    out.join("\\\n")
}
