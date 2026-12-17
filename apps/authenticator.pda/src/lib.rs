//! Authenticator: two-step login codes (TOTP and HOTP) for web sites and services.
//!
//! Accounts are added by typing the secret a site shows, from an `otpauth://` link (a QR code
//! scanned with the camera module, a link opened by another app, the clipboard), or from a
//! file of such links. Tapping an account copies its code; the clipboard is cleared again
//! after 30 seconds or when the app closes.
//!
//! The file, `codes.bin` in the app's folder (`PDA/appdata/authenticator/`):
//!   `ALMANAC-AUTH 1 pbkdf2-sha256 <iterations> <salt in hex>\n`
//!   followed by `pda::crypto::encrypt(key, body, <that first line>)`
//! where key = PBKDF2(password, salt, iterations, 32 bytes) and the body is one otpauth link a
//! line (`otp::list_text`). As in Passwords, the first line is the associated data: changing it
//! makes the file refuse to open, and a wrong password opens nothing. The key lives only while
//! the app is open. The previous file is kept as `codes.bak`.
#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use otp::{Account, Algo, Kind};
use pda::ctl::{self, flags, style, Kind as Ctl, Rect};
use pda::dialog::{self, Input};
use pda::{crypto, fs, AlertKind, App, Event, Font};

const MAGIC: &str = "ALMANAC-AUTH 1 pbkdf2-sha256";
const ITERATIONS: u32 = 20_000; // kept in the file, so it can grow later
const FILE: &str = "codes.bin";
const BACKUP: &str = "codes.bak";
const CLEAR_AFTER: i64 = 30; // seconds a copied code stays on the clipboard
const MAX_ACCOUNTS: usize = 200;

// controls
const LIST: u16 = 1;
const BAR: u16 = 2;
const B_NEW: u16 = 3;
const STATUS: u16 = 4;
const INFO: u16 = 5;
const F_ISSUER: u16 = 10;
const F_NAME: u16 = 11;
const F_SECRET: u16 = 12;
const P_KIND: u16 = 13;
const P_DIGITS: u16 = 14;
const P_ALGO: u16 = 15;
const B_OK: u16 = 16;
const B_CANCEL: u16 = 17;
const QR: u16 = 18;
const B_DONE: u16 = 19;
const LABELS: u16 = 30;

// menus
const M_NEW: u16 = 1;
const M_PASTE: u16 = 2;
const M_IMPORT: u16 = 3;
const M_EXPORT: u16 = 4;
const M_LOCK: u16 = 5;
const M_PASSWORD: u16 = 6;
const M_ABOUT: u16 = 7;

const KINDS: [&str; 3] = ["Every 30 seconds", "Every 60 seconds", "Counter"];
const DIGITS: [&str; 3] = ["6 digits", "7 digits", "8 digits"];
const ALGOS: [&str; 3] = ["SHA-1", "SHA-256", "SHA-512"];

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Locked,
    Main,
    Edit(Option<usize>),
    Qr,
}

struct Authenticator {
    screen: Screen,
    accounts: Vec<Account>,
    key: Option<[u8; 32]>,
    header: String,
    /// The code put on the clipboard, and when (UTC), to take it off again.
    copied: Option<(String, i64)>,
    /// The 30-second window the list was last filled for.
    window: i64,
    /// An otpauth link the app was opened with, offered once it is unlocked.
    pending: Option<String>,
    /// Until then (pda::time::millis) a message shows on the status line: the countdown waits.
    quiet_until: u32,
}

fn utc() -> i64 {
    pda::time::utc().unwrap_or(0)
}

fn bottom() -> i32 {
    pda::screen().height - 18
}

fn button(id: u16, x: i32, text: &str) -> i32 {
    let w = pda::text_width(Font::Std, text) + 14;
    let _ = ctl::add(id, Ctl::Button, Rect::new(x, bottom() + 2, w, Font::Std.height() + 4), text, 0);
    w
}

fn say(text: &str) {
    if pda::text_width(Font::Std, text) < pda::screen().width - 10 {
        dialog::status(Some(text), 0);
    } else {
        pda::alert(AlertKind::Info, "Authenticator", text, "OK");
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{:02x}", x)).collect()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok()).collect()
}

fn derive(password: &str, salt: &[u8], iterations: u32) -> Option<[u8; 32]> {
    let mut key = [0u8; 32];
    crypto::pbkdf2(password.as_bytes(), salt, iterations, &mut key).ok()?;
    Some(key)
}

/// The account's line in the list: its name, then its code (a counter one: its last code).
fn row(a: &Account, t: i64) -> String {
    let code = otp::grouped(&a.code(t));
    match a.kind {
        Kind::Totp { period } if period != 30 => format!("{}\t{} ({}s)", a.title(), code, a.seconds_left(t).unwrap_or(0)),
        Kind::Hotp { counter } => format!("{}\t{} (no. {})", a.title(), code, counter),
        _ => format!("{}\t{}", a.title(), code),
    }
}

impl Authenticator {
    // ---- The file ----

    /// Asks for the password and opens the file, or makes a new one. False when the user gave up.
    fn unlock(&mut self) -> bool {
        let data = match fs::read(FILE) {
            Ok(d) => d,
            Err(pda::Error::NotFound) => return self.first_password(),
            Err(_) => {
                say("codes.bin couldn't be read. Check the card.");
                return false;
            }
        };
        let Some(nl) = data.iter().position(|&c| c == b'\n') else {
            say("codes.bin isn't an Authenticator file.");
            return false;
        };
        let header = String::from_utf8_lossy(&data[..nl]).into_owned();
        let parts: Vec<&str> = header.rsplitn(3, ' ').collect();
        let (Some(salt), Some(iter), Some(magic)) = (parts.first().and_then(|s| unhex(s)), parts.get(1).and_then(|s| s.parse::<u32>().ok()), parts.get(2)) else {
            say("codes.bin isn't an Authenticator file.");
            return false;
        };
        if *magic != MAGIC {
            say("codes.bin was made by a newer Authenticator.");
            return false;
        }
        loop {
            let Some(pw) = dialog::prompt("Authenticator", "Password:", "", Input::Password, 64) else { return false };
            let Some(key) = derive(&pw, &salt, iter) else { return false };
            match crypto::decrypt(&key, &data[nl + 1..], &data[..nl + 1]) {
                Ok(body) => {
                    let (accounts, bad) = otp::parse_list(&String::from_utf8_lossy(&body));
                    self.accounts = accounts;
                    self.key = Some(key);
                    self.header = format!("{}\n", header);
                    if bad > 0 {
                        say(&format!("{} accounts couldn't be read and were left out.", bad));
                    }
                    return true;
                }
                Err(pda::Error::Auth) => {
                    if pda::alert(AlertKind::Error, "Authenticator", "That isn't the password.", "Try Again|Cancel") != Some(0) {
                        return false;
                    }
                }
                Err(_) => {
                    say("codes.bin is damaged. codes.bak may hold an earlier copy.");
                    return false;
                }
            }
        }
    }

    /// A new password, typed twice. Makes the key and the header (with a new salt).
    fn new_password(&mut self, title: &str) -> bool {
        loop {
            let Some(a) = dialog::prompt(title, "New password:", "", Input::Password, 64) else { return false };
            if a.chars().count() < 4 {
                say("At least 4 letters or digits, please.");
                continue;
            }
            let Some(b) = dialog::prompt(title, "The same again:", "", Input::Password, 64) else { return false };
            if a != b {
                say("The two passwords differ. Try again.");
                continue;
            }
            let mut salt = [0u8; 16];
            if crypto::random_bytes(&mut salt).is_err() {
                return false;
            }
            let Some(key) = derive(&a, &salt, ITERATIONS) else { return false };
            self.key = Some(key);
            self.header = format!("{} {} {}\n", MAGIC, ITERATIONS, hex(&salt));
            return true;
        }
    }

    fn first_password(&mut self) -> bool {
        pda::alert(
            AlertKind::Info,
            "Authenticator",
            "Choose a password for your codes. Write it down somewhere safe: without it they can't be opened again.",
            "OK",
        );
        self.new_password("New Password") && self.save()
    }

    fn save(&mut self) -> bool {
        let Some(key) = self.key else { return false };
        let body = otp::list_text(&self.accounts);
        let Ok(sealed) = crypto::encrypt(&key, body.as_bytes(), self.header.as_bytes()) else { return false };
        let mut data = self.header.as_bytes().to_vec();
        data.extend_from_slice(&sealed);
        let ok = fs::write("saving.tmp", &data).is_ok() && {
            let _ = fs::remove(BACKUP);
            let _ = fs::rename(FILE, BACKUP);
            fs::rename("saving.tmp", FILE).is_ok()
        };
        if !ok {
            say("Your accounts couldn't be saved: is the card full?");
        }
        ok
    }

    fn lock(&mut self) {
        if let Some(mut k) = self.key.take() {
            crypto::wipe(&mut k);
        }
        self.accounts.clear();
        self.clear_clipboard();
        self.screen = Screen::Locked;
        pda::set_timer(None);
        ctl::clear();
        let s = pda::screen();
        pda::title("Authenticator");
        let _ = ctl::add(INFO, Ctl::TextView, Rect::new(8, 30, s.width - 16, 60), "", 0);
        let _ = ctl::set_long_text(INFO, "Locked.");
        button(B_OK, 1, "Unlock");
        pda::form_draw();
    }

    // ---- The list ----

    fn show(&mut self) {
        self.screen = Screen::Main;
        ctl::clear();
        let s = pda::screen();
        let fh = Font::Std.height();
        pda::title("Authenticator");
        let _ = ctl::add(BAR, Ctl::Progress, Rect::new(4, 20, s.width - 8, 7), "", 0);
        let _ = ctl::set_range(BAR, 0, 30, 1);
        let y = 30;
        let _ = ctl::add(LIST, Ctl::List, Rect::new(0, y, s.width, bottom() - y - 2), "", 0);
        let _ = ctl::set_style(LIST, style::LIST_COLUMNS);
        let _ = ctl::set_row_menu(LIST, &["Copy Code", "Next Code", "Edit...", "Show as QR Code...", "Delete"]);
        let _ = ctl::add(INFO, Ctl::TextView, Rect::new(8, y + 4, s.width - 16, bottom() - y - 8), "", 0);
        let x = 1 + button(B_NEW, 1, "New") + 4;
        let _ = ctl::add(STATUS, Ctl::Label, Rect::new(x, bottom() + 4, s.width - x - 3, fh), "", flags::RIGHT);
        pda::form_draw();
        self.window = -1;
        self.tick();
    }

    /// Each second while the list shows: the bar, and the codes when they change.
    fn tick(&mut self) {
        let t = utc();
        if let Some((_, at)) = &self.copied {
            if t - at >= CLEAR_AFTER {
                self.clear_clipboard();
            }
        }
        if self.screen != Screen::Main {
            return;
        }
        let left = 30 - (t.rem_euclid(30)) as i32;
        let _ = ctl::set_value(BAR, left);
        ctl::draw(BAR);
        if !self.accounts.is_empty() && pda::time::millis().wrapping_sub(self.quiet_until) as i32 >= 0 {
            let text = if t < 1_700_000_000 { "Set the clock first!".to_string() } else { format!("New codes in {} s", left) };
            let _ = ctl::set_text(STATUS, &text);
            ctl::draw(STATUS);
        }
        let has_long = self.accounts.iter().any(|a| matches!(a.kind, Kind::Totp { period } if period != 30));
        if t / 30 != self.window || has_long {
            self.window = t / 30;
            self.fill();
        }
        // the next whole second
        let ms = 1000 - (pda::time::millis() % 1000);
        pda::set_timer(Some(ms.max(50)));
    }

    fn fill(&mut self) {
        let t = utc();
        let rows: Vec<String> = self.accounts.iter().map(|a| row(a, t)).collect();
        let empty = rows.is_empty();
        let _ = ctl::set_items(LIST, &rows);
        let _ = ctl::show(LIST, !empty);
        let _ = ctl::show(INFO, empty);
        let _ = ctl::set_long_text(
            INFO,
            if empty {
                "No accounts yet.\n\nWhen a site offers two-step login, tap New and type the secret it shows, or scan its QR code with the camera module.\n\nTap an account to copy its code."
            } else {
                ""
            },
        );
        if empty {
            let _ = ctl::set_text(STATUS, "");
        }
        for id in [LIST, INFO, STATUS] {
            ctl::draw(id);
        }
    }

    fn copy(&mut self, n: usize) {
        let Some(a) = self.accounts.get(n) else { return };
        let code = a.code(utc());
        dialog::clipboard_set(&code);
        self.copied = Some((code, utc()));
        dialog::status(Some("Code copied"), 1500);
        self.quiet_until = pda::time::millis().wrapping_add(1600);
    }

    fn clear_clipboard(&mut self) {
        if let Some((code, _)) = self.copied.take() {
            if dialog::clipboard() == code {
                dialog::clipboard_set("");
            }
        }
    }

    fn next_code(&mut self, n: usize) {
        let Some(a) = self.accounts.get_mut(n) else { return };
        match &mut a.kind {
            Kind::Hotp { counter } => {
                *counter += 1;
                self.save();
                self.fill();
                self.copy(n);
            }
            Kind::Totp { .. } => say("It changes by itself every few seconds."),
        }
    }

    fn delete(&mut self, n: usize) {
        let Some(a) = self.accounts.get(n) else { return };
        let q = format!(
            "Delete {}? Without it you can't log in there with a code unless you have another copy.",
            a.title()
        );
        if pda::alert(AlertKind::Confirm, "Delete Account", &q, "Delete|Cancel") == Some(0) {
            self.accounts.remove(n);
            self.save();
            self.fill();
        }
    }

    /// Adds an account from a link, after asking.
    fn offer(&mut self, link: &str) {
        match Account::from_uri(link) {
            Ok(a) => {
                if self.accounts.iter().any(|b| b.secret == a.secret && b.name == a.name) {
                    return say(&format!("{} is already here.", a.title()));
                }
                let q = format!("Add {}?", a.title());
                if pda::alert(AlertKind::Confirm, "New Account", &q, "Add|Cancel") == Some(0) {
                    self.add(a);
                }
            }
            Err(why) => pda::alert(AlertKind::Error, "Authenticator", &format!("This link can't be used. {}", why), "OK").map_or((), drop),
        }
    }

    fn add(&mut self, a: Account) {
        if self.accounts.len() >= MAX_ACCOUNTS {
            return say("200 accounts: delete one first.");
        }
        self.accounts.push(a);
        self.save();
        if self.screen == Screen::Main {
            self.fill();
        }
    }

    // ---- An account's form ----

    fn label(&self, n: u16, y: i32, text: &str) {
        let _ = ctl::add(LABELS + n, Ctl::Label, Rect::new(2, y, 62, Font::Bold.height()), text, flags::RIGHT);
        let _ = ctl::set_font(LABELS + n, Font::Bold);
    }

    fn popup(&self, id: u16, y: i32, items: &[&str], at: usize) {
        let s = pda::screen();
        let _ = ctl::add(id, Ctl::Popup, Rect::new(68, y, s.width - 74, Font::Std.height() + 2), "", 0);
        let _ = ctl::set_items(id, items);
        let _ = ctl::set_value(id, at as i32);
    }

    fn show_edit(&mut self, n: Option<usize>) {
        pda::set_timer(None);
        self.screen = Screen::Edit(n);
        let a = n.and_then(|n| self.accounts.get(n)).cloned();
        ctl::clear();
        let s = pda::screen();
        let fh = Font::Std.height() + 2;
        pda::title(if a.is_some() { "Edit Account" } else { "New Account" });
        let w = s.width - 74;
        self.label(0, 28, "Site:");
        let _ = ctl::field(F_ISSUER, Rect::new(68, 28, w, fh), 40, a.as_ref().map_or("", |a| &a.issuer), 0);
        let _ = ctl::set_hint(F_ISSUER, "GitHub");
        self.label(1, 50, "Account:");
        let _ = ctl::field(F_NAME, Rect::new(68, 50, w, fh), 60, a.as_ref().map_or("", |a| &a.name), 0);
        let _ = ctl::set_hint(F_NAME, "you@example.org");
        if a.is_none() {
            self.label(2, 72, "Secret:");
            let _ = ctl::field(F_SECRET, Rect::new(68, 72, w, fh), 128, "", 0);
            let _ = ctl::set_hint(F_SECRET, "the letters the site shows");
            self.label(3, 98, "Changes:");
            self.popup(P_KIND, 98, &KINDS, 0);
            self.label(4, 120, "Length:");
            self.popup(P_DIGITS, 120, &DIGITS, 0);
            self.label(5, 142, "Hash:");
            self.popup(P_ALGO, 142, &ALGOS, 0);
            let _ = ctl::add(INFO, Ctl::Label, Rect::new(8, 166, s.width - 16, Font::Std.height() * 2 + 2), "Leave these as they are unless the site says otherwise.", 0);
            let _ = ctl::set_style(INFO, style::LABEL_WRAP);
        }
        let x = 1 + button(B_OK, 1, "OK") + 4;
        let _ = ctl::set_style(B_OK, style::BUTTON_DEFAULT);
        button(B_CANCEL, x, "Cancel");
        pda::form_draw();
        let _ = ctl::focus(if a.is_none() { F_ISSUER } else { F_NAME });
    }

    fn finish_edit(&mut self, n: Option<usize>) {
        let issuer = ctl::field_text(F_ISSUER).trim().to_string();
        let name = ctl::field_text(F_NAME).trim().to_string();
        if issuer.is_empty() && name.is_empty() {
            return say("Give the site or the account's name.");
        }
        if let Some(a) = n.and_then(|n| self.accounts.get_mut(n)) {
            a.issuer = issuer;
            a.name = name;
        } else {
            let text = ctl::field_text(F_SECRET);
            if text.trim().to_ascii_lowercase().starts_with("otpauth://") {
                return self.show_then_offer(&text);
            }
            let Some(secret) = otp::base32_decode(&text) else {
                return say("The secret is letters A-Z and digits 2-7, as the site shows it.");
            };
            if secret.len() < 10 {
                let q = "That secret is very short. Sites give 16 letters or more. Use it anyway?";
                if pda::alert(AlertKind::Confirm, "New Account", q, "Use It|Go Back") != Some(0) {
                    return;
                }
            }
            let v = |id| ctl::value(id).unwrap_or(0).max(0) as usize;
            let kind = match v(P_KIND) {
                1 => Kind::Totp { period: 60 },
                2 => Kind::Hotp { counter: 0 },
                _ => Kind::Totp { period: 30 },
            };
            let algo = [Algo::Sha1, Algo::Sha256, Algo::Sha512][v(P_ALGO).min(2)];
            let digits = 6 + v(P_DIGITS).min(2) as u32;
            if self.accounts.len() >= MAX_ACCOUNTS {
                return say("200 accounts: delete one first.");
            }
            self.accounts.push(Account { issuer, name, secret, algo, digits, kind });
        }
        self.save();
        self.show();
    }

    fn show_then_offer(&mut self, link: &str) {
        let link = link.trim().to_string();
        self.show();
        self.offer(&link);
    }

    // ---- A QR code for another device ----

    fn show_qr(&mut self, n: usize) {
        let Some(a) = self.accounts.get(n).cloned() else { return };
        let q = "Anyone who sees or photographs this code can make your login codes. Show it only to set up another device of yours.";
        if pda::alert(AlertKind::Confirm, "Show as QR Code", q, "Show|Cancel") != Some(0) {
            return;
        }
        pda::set_timer(None);
        self.screen = Screen::Qr;
        ctl::clear();
        let s = pda::screen();
        pda::title(&a.title());
        let side = (s.width - 20).min(bottom() - 30);
        let _ = ctl::add(QR, Ctl::Qr, Rect::new((s.width - side) / 2, 22, side, side), "", 0);
        let _ = ctl::set_long_text(QR, &a.to_uri());
        button(B_DONE, 1, "Done");
        pda::form_draw();
    }

    // ---- Files on the card ----

    fn import(&mut self) {
        let Ok(text) = fs::read_to_string("import.txt") else {
            return say("Put the links in import.txt in the card's PDA/appdata/authenticator, one a line, then choose Import again.");
        };
        let (found, bad) = otp::parse_list(&text);
        let new: Vec<Account> = found.into_iter().filter(|a| !self.accounts.iter().any(|b| b.secret == a.secret && b.name == a.name)).collect();
        if new.is_empty() {
            return say(if bad > 0 { "import.txt has no links this app can read." } else { "Nothing new in import.txt." });
        }
        let q = format!("Add {} accounts from import.txt? Delete the file afterwards: it isn't protected.", new.len());
        if pda::alert(AlertKind::Confirm, "Import", &q, "Add|Cancel") != Some(0) {
            return;
        }
        let room = MAX_ACCOUNTS.saturating_sub(self.accounts.len());
        let n = new.len().min(room);
        self.accounts.extend(new.into_iter().take(n));
        self.save();
        self.fill();
        if pda::alert(AlertKind::Confirm, "Import", &format!("{} added. Delete import.txt now?", n), "Delete|Keep") == Some(0) {
            let _ = fs::remove("import.txt");
        }
    }

    fn export(&mut self) {
        if self.accounts.is_empty() {
            return say("There is nothing to export.");
        }
        let q = "export.txt will hold every secret unprotected, for another authenticator to import. Anyone with the card can read it. Delete it as soon as it is copied.";
        if pda::alert(AlertKind::Confirm, "Export", q, "Export|Cancel") != Some(0) {
            return;
        }
        match fs::write("export.txt", otp::list_text(&self.accounts)) {
            Ok(()) => say("Saved as export.txt in the card's PDA/appdata/authenticator."),
            Err(_) => say("export.txt couldn't be saved: is the card full?"),
        }
    }

    fn change_password(&mut self) {
        let (key, header) = (self.key, self.header.clone());
        if self.new_password("Change Password") {
            if self.save() {
                say("The password is changed.");
            } else {
                self.key = key;
                self.header = header;
            }
        }
    }

    // ---- Events ----

    fn control(&mut self, id: u16, value: i32) {
        match (self.screen, id) {
            (Screen::Locked, B_OK) => self.open(),
            (Screen::Main, LIST) if value >= 0 => self.copy(value as usize),
            (Screen::Main, B_NEW) => self.show_edit(None),
            (Screen::Edit(n), B_OK) => self.finish_edit(n),
            (Screen::Edit(_), B_CANCEL) | (Screen::Qr, B_DONE) => self.show(),
            _ => {}
        }
    }

    fn menu(&mut self, id: u16) {
        if id == M_ABOUT {
            pda::alert(
                AlertKind::Info,
                "About Authenticator",
                "Authenticator 1.0\n\nTwo-step login codes (TOTP, HOTP). Your accounts are kept encrypted with your password in codes.bin, as otpauth links any authenticator can import.\n\nCodes need the right time: check the clock if a site refuses them.",
                "OK",
            );
            return;
        }
        if self.screen == Screen::Locked {
            return say("Unlock first.");
        }
        if self.screen != Screen::Main {
            return say("Finish this first.");
        }
        match id {
            M_NEW => self.show_edit(None),
            M_PASTE => {
                let text = dialog::clipboard();
                if text.trim().to_ascii_lowercase().starts_with("otpauth://") {
                    dialog::clipboard_set("");
                    self.offer(&text);
                } else {
                    say("Copy an otpauth:// link first.");
                }
            }
            M_IMPORT => self.import(),
            M_EXPORT => self.export(),
            M_LOCK => self.lock(),
            M_PASSWORD => self.change_password(),
            _ => {}
        }
    }

    fn row_menu(&mut self, row: i32, item: i32) {
        if row < 0 || self.screen != Screen::Main {
            return;
        }
        let n = row as usize;
        match item {
            0 => self.copy(n),
            1 => self.next_code(n),
            2 => self.show_edit(Some(n)),
            3 => self.show_qr(n),
            4 => self.delete(n),
            _ => {}
        }
    }

    /// Unlocks, then shows the list and offers the link the app was opened with.
    fn open(&mut self) {
        if !self.unlock() {
            return self.lock();
        }
        self.show();
        if let Some(link) = self.pending.take() {
            self.offer(&link);
        }
    }
}

impl App for Authenticator {
    fn start() -> Self {
        for (m, id, label, key) in [
            ("Codes", M_NEW, "New Account...", Some('N')),
            ("Codes", M_PASTE, "Add Copied Link", Some('V')),
            ("Codes", M_IMPORT, "Import from Card...", None),
            ("Codes", M_EXPORT, "Export to Card...", None),
            ("Codes", M_LOCK, "Lock", Some('L')),
            ("Options", M_PASSWORD, "Change Password...", None),
            ("Options", M_ABOUT, "About Authenticator", None),
        ] {
            let _ = pda::menu::add(m, id, label, key);
        }
        let pending = pda::handoff::launch_text().filter(|t| t.to_ascii_lowercase().starts_with("otpauth:"));
        let mut a = Authenticator {
            screen: Screen::Locked,
            accounts: Vec::new(),
            key: None,
            header: String::new(),
            copied: None,
            window: -1,
            pending,
            quiet_until: 0,
        };
        if pda::time::utc().is_none() {
            pda::alert(AlertKind::Error, "Authenticator", "Authenticator needs a newer system (revision 52): update the Almanac first.", "OK");
            pda::exit();
            return a;
        }
        a.lock();
        a.open();
        a
    }

    fn event(&mut self, e: &Event) {
        match *e {
            Event::Control { id, value, .. } => self.control(id, value),
            Event::Menu(id) => self.menu(id),
            Event::RowMenu { row, item, .. } => self.row_menu(row, item),
            Event::Timer => self.tick(),
            _ => {}
        }
    }

    fn stop(&mut self) {
        self.clear_clipboard();
        if let Some(mut k) = self.key.take() {
            crypto::wipe(&mut k);
        }
    }
}

pda::app!(Authenticator);
