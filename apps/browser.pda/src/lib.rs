//! Browser: web pages as text, Gemini capsules and Gopher holes (pda.h revisions 29 and 30).
//!
//! Pages are made into the text view's light Markdown by our own converters (`html`,
//! `gem`, `gopher`, in the Apps repo's `crates/webtext`): headings, paragraphs, lists, quotes, bold, links, tables as lines. No
//! pictures. With page styles on (the settings page's `css`, on by default) a web page of up
//! to DOM_MAX bytes becomes a tree, its style sheets (`<style>`, and up to SHEETS_MAX linked
//! ones, fetched first) are applied with `css`, and the tree is made text: hidden parts left
//! out, bold, upper case, list markers, `::before`/`::after` and red text as the page says.
//! With scripts on (the settings page's `js`, off by default, or the site's own choice in
//! `js_sites.txt`) the tree goes to the `js` crate (Duktape) with up to js::SCRIPTS_MAX
//! external scripts fetched first; the engine stays with the page, so taps on elements with
//! click handlers (`js:N` links), `javascript:` links and timers run there and the page is
//! made text again when they change it.
//! Long pages come a part at a time. Back and Forward, a start page with the bookmarks and
//! recent pages, Find, Save for Reader (a book in PDA/books/).
//!
//! The app's files: `bookmarks.txt` and `history.txt` (a page a line: address, a tab, the
//! title), `home.txt` (the home page's address; none: the start page), `js_sites.txt` (a site
//! a line: its host, a tab, `on` or `off`: scripts there whatever the setting says).
#![no_std]

extern crate alloc;

use webtext::{article, css, doc, dom, gem, gopher, html, url};

use alloc::collections::BTreeSet;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use pda::ctl::{self, Kind, Rect};
use pda::dialog;
use pda::fs::{self, DocKind};
use pda::net::{self, NetError, News, Request};
use pda::{settings, AlertKind, App, Event, Font};

use doc::{escape, fold, Doc};

mod aloud;
mod forms;

const URL_F: u16 = 1;
const GO: u16 = 2;
const VIEW: u16 = 3;
const BACK: u16 = 4;
const FWD: u16 = 5;
const HOME_B: u16 = 6;
const STATUS: u16 = 7;
const PIC_VIEW: u16 = 8;
const PIC_DONE: u16 = 9;

const M_RELOAD: u16 = 1;
const M_STOP: u16 = 2;
const M_FIND: u16 = 3;
const M_SAVE: u16 = 4;
const M_BOOKMARK: u16 = 5;
const M_HOME: u16 = 10;
const M_BOOKMARKS: u16 = 11;
const M_DEL_BOOKMARK: u16 = 12;
const M_HISTORY: u16 = 13;
const M_CLEAR_HISTORY: u16 = 14;
const M_SET_HOME: u16 = 20;
const M_START_HOME: u16 = 21;
const M_COOKIES: u16 = 22;
const M_ABOUT: u16 = 23;
const M_PREFS: u16 = 24;
const M_JS_SITE: u16 = 6;
const M_ARTICLE: u16 = 7;
const M_COPY_URL: u16 = 8;
const M_SEND: u16 = 9;
const M_SPEAK: u16 = 15;

const START: &str = "about:start";
/// Pages left kept in memory for Back and Forward, and the text they may take together.
const KEPT_MAX: usize = 8;
const KEPT_BYTES: usize = 192 * 1024;
const HISTORY_MAX: usize = 50;
const BOOKMARKS_MAX: usize = 100;
const BODY_MAX: u32 = 512 * 1024;
const REDIRECTS_MAX: u32 = 5;
/// Pages up to this size get their styles (a bigger one is read as it goes, without CSS).
const DOM_MAX: usize = 256 * 1024;
/// What a page's tree, styles and text take at most, beyond its bytes, in times its size
/// (tests/speed/browser.sh on a 172 KB page, 2026-12-16: 11.7x with its styles, 17x with
/// its script too: Duktape's heap and the script's copy of the tree).
const TREE_TIMES: usize = 13;
const SCRIPT_TIMES: usize = 18;

/// Whether `bytes` more could be had now: a block asked for and given back. On the device
/// pda_malloc says no when the app heap is short, and try_reserve hands that back instead
/// of stopping the app, so a big page is shown plain rather than not at all. (The
/// simulator's heap is the PC's: it always has room.)
fn room_for(bytes: usize) -> bool {
    let mut v: Vec<u8> = Vec::new();
    v.try_reserve_exact(bytes).is_ok()
}
/// Linked style sheets fetched for a page, each up to SHEET_MAX bytes.
const SHEETS_MAX: usize = 6;
const SHEET_MAX: u32 = 96 * 1024;
/// Style sheets kept for the next pages (most sites use the same ones on every page).
const SHEET_CACHE: usize = 6;

/// How a page was reached: what happens to Back and Forward once it has come.
#[derive(Clone, Copy, PartialEq)]
enum Nav {
    New,
    Back,
    Forward,
    Reload,
}

enum Loading {
    Web(i32),
    Gemini { id: i32, url: String, data: Vec<u8>, redirects: u32 },
    Gopher { id: i32, target: gopher::Target, data: Vec<u8> },
    /// A page's linked style sheets and scripts, fetched one at a time before it is shown.
    Styles(StylesWait),
}

struct StylesWait {
    id: i32,
    dom: dom::Dom,
    status: u16,
    /// What is still to fetch (an address, true for a script) and the text of what came, in
    /// order.
    todo: Vec<(String, bool)>,
    got: Vec<String>,
    scripts: bool,
}

/// Scripts' dialogs and clocks, from the device.
struct PdaHost;

impl js::Host for PdaHost {
    fn alert(&mut self, msg: &str) {
        pda::alert(AlertKind::Info, "The page says", msg, "OK");
    }
    fn confirm(&mut self, msg: &str) -> bool {
        pda::alert(AlertKind::Confirm, "The page asks", msg, "OK|Cancel") == Some(0)
    }
    fn prompt(&mut self, msg: &str, default: &str) -> Option<String> {
        dialog::prompt("The page asks", msg, default, dialog::Input::Text, 255)
    }
    fn now_ms(&self) -> f64 {
        pda::time::now() as f64 * 1000.0 // local time, shown as if it were UTC
    }
    fn ticks(&self) -> u32 {
        pda::time::millis()
    }
}

/// The shortest wait between a page's timers (they keep the device awake).
const TIMER_MIN_MS: u32 = 250;

struct Page {
    url: String,
    doc: Doc,
    part: usize,
}

/// A page left, kept for Back and Forward: shown again at once and where it was read.
struct Kept {
    page: Page,
    scroll: i32,
}

/// About what a page's text takes in memory.
fn doc_bytes(d: &Doc) -> usize {
    d.title.len() + d.blocks.iter().map(|b| b.len() + 24).sum::<usize>() + d.links.iter().map(|l| l.len() + 24).sum::<usize>()
}

struct Browser {
    page: Page,
    back: Vec<String>,
    fwd: Vec<String>,
    loading: Option<(Loading, String, Nav)>,
    bookmarks: Vec<(String, String)>,
    history: Vec<(String, String)>,
    home: String,
    /// Recently fetched style sheets: address, text.
    sheets: Vec<(String, String)>,
    /// The page's scripts and tree, and its style sheets, while it is shown.
    engine: Option<js::Engine>,
    sheet: Option<css::Sheet>,
    /// Sites whose scripts are on or off whatever the setting says.
    js_sites: Vec<(String, String)>,
    /// A page's picture, fetched when asked for and shown over the page.
    pics: picview::Viewer,
    /// Article View: web pages shown as their main article only (until turned off).
    article: bool,
    /// What the status line says once the page loading is shown.
    note: Option<&'static str>,
    /// Pages left, the newest last (not those with scripts: their engine is gone).
    kept: Vec<Kept>,
    /// Read Aloud, while it reads (aloud.rs).
    reading: Option<aloud::Reading>,
}

/// Page styles: on unless switched off (and on for systems without settings pages).
fn css_on() -> bool {
    pda::api_version().1 < 19 || settings::switch("css")
}

fn host_of(u: &str) -> String {
    url::host_port(u).map(|(h, _)| h.to_ascii_lowercase()).unwrap_or_default()
}

fn read_list(name: &str) -> Vec<(String, String)> {
    let Ok(text) = fs::read_to_string(name) else {
        return Vec::new();
    };
    text.lines()
        .filter_map(|l| l.split_once('\t'))
        .map(|(u, t)| (u.to_string(), t.to_string()))
        .collect()
}

fn write_list(name: &str, list: &[(String, String)]) {
    let mut s = String::new();
    for (u, t) in list {
        s.push_str(u);
        s.push('\t');
        s.push_str(&t.replace(['\t', '\n'], " "));
        s.push('\n');
    }
    let _ = fs::write(name, s);
}

fn button(id: u16, x: i32, y: i32, text: &str) -> i32 {
    let w = pda::text_width(Font::Std, text) + 16;
    let _ = ctl::add(id, Kind::Button, Rect::new(x, y, w, Font::Std.height() + 4), text, 0);
    w
}

/// Why a page could not be loaded, in words.
fn net_words(e: NetError) -> &'static str {
    match e {
        NetError::Offline => "Wi-Fi is off or not connected. Turn it on in Settings, Wi-Fi.",
        NetError::Dns => "There is no site with that name.",
        NetError::Connect => "The site refused the connection or could not be reached.",
        NetError::Timeout => "The site did not answer in time.",
        NetError::Tls => "A secure connection could not be made.",
        NetError::Cert => "The site's certificate is not from a trusted authority, so it may not be the real site.",
        NetError::CertName => "The site's certificate is for another name.",
        NetError::CertDate => "The site's certificate has expired, or the clock is wrong.",
        NetError::CertChanged => "The capsule's certificate is not the one it showed before. It may have been renewed, or someone may be in the way.",
        NetError::Closed => "The connection broke.",
        NetError::Protocol => "The site's answer could not be read.",
        NetError::TooBig => "The page is over 512 KB, too big to show.",
        NetError::Redirects => "The site sent the Browser round in circles.",
        NetError::NoMemory => "There is not enough memory for this page.",
        NetError::Other(_) => "Something went wrong.",
    }
}

fn error_doc(what: &str, why: &str) -> Doc {
    let mut d = Doc { title: String::from("Not loaded"), ..Doc::default() };
    d.blocks.push(format!("# {}", escape(what)));
    d.text(why);
    d
}

impl Browser {
    fn start_doc(&self) -> Doc {
        let mut d = Doc { title: String::from("Browser"), ..Doc::default() };
        d.text("Type a web (https://), Gemini (gemini://) or Gopher (gopher://) address above and tap Go. Pages are shown as text.");
        d.blocks.push(String::from("## Bookmarks"));
        if self.bookmarks.is_empty() {
            d.text("None yet: open a page, then Page, Add Bookmark.");
        }
        for (u, t) in self.bookmarks.clone() {
            let n = d.link(u);
            d.blocks.push(format!("- [{}](l:{})", escape(&t), n));
        }
        if !self.history.is_empty() {
            d.blocks.push(String::from("## Recent"));
            for (u, t) in self.history.iter().take(5).cloned().collect::<Vec<_>>() {
                let n = d.link(u);
                d.blocks.push(format!("- [{}](l:{})", escape(&t), n));
            }
        }
        d
    }

    fn status(&self, text: &str) {
        let _ = ctl::set_text(STATUS, text);
        ctl::draw(STATUS);
    }

    /// The page's title for the title bar.
    fn page_title(&self) -> String {
        let mut title = if self.page.doc.title.is_empty() { url::short(&self.page.url).to_string() } else { self.page.doc.title.clone() };
        if title.len() > 24 {
            let mut cut = 21;
            while !title.is_char_boundary(cut) {
                cut -= 1;
            }
            title.truncate(cut);
            title.push_str("...");
        }
        title
    }

    fn show_page(&mut self) {
        self.pics.close();
        let _ = ctl::set_text(URL_F, if self.page.url == START { "" } else { &self.page.url });
        pda::title(&self.page_title());
        let _ = ctl::set_long_text(VIEW, &self.page.doc.part_text(self.page.part));
        let _ = ctl::show(BACK, !self.back.is_empty());
        let _ = ctl::show(FWD, !self.fwd.is_empty());
        let _ = ctl::set_text(STATUS, "");
        pda::form_draw();
    }

    /// Fetches a page's picture (a link to img:URL) to show it over the page.
    fn picture(&mut self, u: &str) {
        self.stop();
        match self.pics.fetch(u) {
            Ok(()) => self.status("Loading picture..."),
            Err(why) => dialog::status(Some(&why), 0),
        }
    }

    fn picture_done(&mut self, id: i32) {
        // the page's own controls, those showing, hidden while the picture is shown
        let mut hide = alloc::vec![URL_F, GO, VIEW, HOME_B, STATUS];
        if !self.back.is_empty() {
            hide.push(BACK);
        }
        if !self.fwd.is_empty() {
            hide.push(FWD);
        }
        let title = self.page_title();
        let _ = ctl::set_text(STATUS, ""); // drawn when the page is shown again
        if let Some(Err(why)) = self.pics.net_done(id, &hide, &title) {
            ctl::draw(STATUS);
            dialog::status(Some(&why), 0);
        }
    }

    fn stop(&mut self) {
        self.pics.stop();
        self.note = None;
        match self.loading.take() {
            Some((Loading::Web(id), ..)) => net::close(id),
            Some((Loading::Styles(w), ..)) => net::close(w.id),
            Some((Loading::Gemini { id, .. } | Loading::Gopher { id, .. }, ..)) => net::disconnect(id),
            None => {}
        }
        self.status("");
    }

    /// Starts loading `u`; the page shown stays until the new one has come.
    fn go(&mut self, u: &str, nav: Nav) {
        self.stop();
        self.stop_reading(); // another page
        if nav == Nav::Back || nav == Nav::Forward {
            if let Some(i) = self.kept.iter().rposition(|k| k.page.url == u) {
                let k = self.kept.remove(i);
                let (part, scroll) = (k.page.part, k.scroll);
                self.arrive(k.page.url, k.page.doc, nav);
                if part != 0 {
                    self.page.part = part;
                    self.show_page();
                }
                let _ = ctl::set_value(VIEW, scroll);
                return;
            }
        }
        if u == START {
            let d = self.start_doc();
            self.arrive(START.to_string(), d, nav);
            return;
        }
        match url::scheme(u).as_deref() {
            Some("http" | "https") => match Request::get(u).max_bytes(BODY_MAX).send() {
                Ok(id) => self.loading = Some((Loading::Web(id), u.to_string(), nav)),
                Err(e) => return self.refused(u, e, nav),
            },
            Some("gemini") => {
                if let Err(e) = self.gemini(u, 0, nav) {
                    return self.refused(u, e, nav);
                }
            }
            Some("gopher") => {
                if let Err(e) = self.gopher(u, nav) {
                    return self.refused(u, e, nav);
                }
                if self.loading.is_none() {
                    return; // a search not asked for
                }
            }
            _ => {
                dialog::status(Some("The Browser opens web, Gemini and Gopher addresses only."), 0);
                return;
            }
        }
        self.status("Loading...");
    }

    fn gemini(&mut self, u: &str, redirects: u32, nav: Nav) -> pda::Result<()> {
        let Some((host, port)) = url::host_port(u) else {
            return Err(pda::Error::Invalid);
        };
        let id = net::connect(&host, port, false, true)?;
        self.loading = Some((Loading::Gemini { id, url: u.to_string(), data: Vec::new(), redirects }, u.to_string(), nav));
        Ok(())
    }

    /// A gopher address: a search asks for its words first; files that are not text are refused.
    fn gopher(&mut self, u: &str, nav: Nav) -> pda::Result<()> {
        let Some(mut t) = gopher::parse(u) else {
            return Err(pda::Error::Invalid);
        };
        let mut u = u.to_string();
        match t.kind {
            '0' | '1' | 'h' => {}
            '7' if t.search.is_none() => {
                let Some(q) = dialog::prompt("Browser", "Search for", "", dialog::Input::Text, 255) else {
                    return Ok(());
                };
                u = gopher::with_search(&u, &q);
                t.search = Some(q);
            }
            '7' => {}
            _ => {
                dialog::status(Some("That is a file, not a page: the Browser shows text only."), 0);
                return Ok(());
            }
        }
        let id = net::connect(&t.host, t.port, false, false)?;
        self.loading = Some((Loading::Gopher { id, target: t, data: Vec::new() }, u, nav));
        Ok(())
    }

    fn gopher_news(&mut self, id: i32, news: News) {
        let Some((Loading::Gopher { id: gid, target, data }, ..)) = self.loading.as_mut() else {
            return;
        };
        if *gid != id {
            return;
        }
        let err = match news {
            News::Open(Ok(())) => {
                let _ = net::write(id, target.request().as_bytes());
                return;
            }
            News::Data => {
                let mut buf = [0u8; 2048];
                while let Ok(n @ 1..) = net::read(id, &mut buf) {
                    if data.len() + n > BODY_MAX as usize {
                        break;
                    }
                    data.extend_from_slice(&buf[..n]);
                }
                return;
            }
            News::Open(Err(e)) | News::Closed(Some(e)) => Some(e),
            News::Closed(None) => None,
            _ => return,
        };
        net::disconnect(id);
        let Some((Loading::Gopher { target, data, .. }, u, nav)) = self.loading.take() else {
            return;
        };
        self.status("");
        if let Some(e) = err {
            if data.is_empty() {
                return self.arrive(u, error_doc("Not loaded", net_words(e)), nav);
            }
        }
        let text = String::from_utf8_lossy(&data);
        let mut d = match target.kind {
            '0' => gopher::text_to_doc(&text),
            'h' => html::to_doc(&u, &text),
            _ => gopher::menu_to_doc(&text),
        };
        if d.blocks.is_empty() {
            d.text("The page is empty.");
        }
        self.arrive(u, d, nav);
    }

    fn refused(&mut self, u: &str, e: pda::Error, nav: Nav) {
        let why = match e {
            pda::Error::Denied => "The Browser is not allowed to use the network. Allow it from the launcher: hold the Browser's icon, then Info.",
            pda::Error::Invalid => "That address could not be used.",
            pda::Error::Limit => "Too many pages are loading at once.",
            _ => "There is not enough memory.",
        };
        self.arrive(u.to_string(), error_doc("Not loaded", why), nav);
    }

    /// A page has come (or failed): it is shown, and Back, Forward and history follow.
    fn arrive(&mut self, u: String, doc: Doc, nav: Nav) {
        let scripted = self.engine.is_some();
        let scroll = ctl::value(VIEW).unwrap_or(0);
        self.engine = None;
        self.sheet = None;
        pda::set_timer(None);
        let mut old = core::mem::replace(&mut self.page, Page { url: u, doc, part: 0 });
        if nav != Nav::Reload && !scripted && old.url != START && old.url != self.page.url && old.doc.title != "Not loaded" {
            let url = old.url.clone();
            let doc = core::mem::take(&mut old.doc);
            self.keep(Kept { page: Page { url, doc, part: old.part }, scroll });
        }
        if old.url != self.page.url || nav != Nav::Reload {
            match nav {
                Nav::New => {
                    self.back.push(old.url);
                    self.fwd.clear();
                }
                Nav::Back => {
                    self.back.pop();
                    self.fwd.push(old.url);
                }
                Nav::Forward => {
                    self.fwd.pop();
                    self.back.push(old.url);
                }
                Nav::Reload => {}
            }
        }
        if self.back.len() > HISTORY_MAX {
            self.back.remove(0);
        }
        let p = &self.page;
        if p.url != START && p.doc.title != "Not loaded" {
            let t = if p.doc.title.is_empty() { url::short(&p.url).to_string() } else { p.doc.title.clone() };
            let u = p.url.clone();
            self.history.retain(|(hu, _)| *hu != u);
            self.history.insert(0, (u, t));
            self.history.truncate(HISTORY_MAX);
            write_list("history.txt", &self.history);
        }
        self.show_page();
        if let Some(n) = self.note.take() {
            self.status(n);
        }
    }

    /// Keeps a page left, dropping the oldest ones past KEPT_MAX or KEPT_BYTES.
    fn keep(&mut self, k: Kept) {
        self.kept.retain(|o| o.page.url != k.page.url);
        if doc_bytes(&k.page.doc) > KEPT_BYTES {
            return;
        }
        self.kept.push(k);
        while self.kept.len() > KEPT_MAX || self.kept.iter().map(|k| doc_bytes(&k.page.doc)).sum::<usize>() > KEPT_BYTES {
            self.kept.remove(0);
        }
    }

    fn web_done(&mut self, id: i32, u: String, nav: Nav) {
        let a = net::answer(id);
        let final_url = net::url(id);
        net::close(id);
        let a = match a {
            Ok(a) => a,
            Err(_) => return self.arrive(u, error_doc("Not loaded", "Something went wrong."), nav),
        };
        if let Some(e) = a.error {
            return self.arrive(u, error_doc("Not loaded", net_words(e)), nav);
        }
        let u = if final_url.is_empty() { u } else { final_url };
        let ty = a.content_type.to_ascii_lowercase();
        let is_html = ty.starts_with("text/html") || ty.starts_with("application/xhtml") || (ty.is_empty() && a.body.starts_with(b"<"));
        if is_html && self.article {
            if a.body.len() <= DOM_MAX && room_for(a.body.len() * TREE_TIMES) {
                let tree = dom::parse(&html::decode(&a.body, &a.content_type));
                if let Some(n) = article::find(&tree).filter(|_| !tree.cut) {
                    let d = html::article_doc(&u, &tree, n, None);
                    self.note = Some("Article View");
                    return self.finish_web(u, d, a.status, nav);
                }
            }
            self.note = Some("No article"); // the whole page, then
        }
        let times = if self.js_on(&u) { SCRIPT_TIMES } else { TREE_TIMES };
        let fits = a.body.len() <= DOM_MAX && room_for(a.body.len() * times);
        if is_html && (css_on() || self.js_on(&u)) && !fits {
            self.note = Some("Big page: plain"); // read as it goes, without styles
        }
        if is_html && (css_on() || self.js_on(&u)) && fits {
            let text = html::decode(&a.body, &a.content_type);
            drop(a.body);
            return self.styled(u, &text, a.status, nav);
        }
        let d = if is_html {
            html::to_doc(&u, &html::decode(&a.body, &a.content_type))
        } else if ty.starts_with("text/gemini") {
            gem::to_doc(&u, &String::from_utf8_lossy(&a.body))
        } else if ty.starts_with("text/") || ty.contains("json") || ty.contains("xml") {
            Doc::from_plain(String::new(), &html::decode(&a.body, &a.content_type))
        } else {
            let kb = (a.body.len() + 1023) / 1024;
            error_doc("Not shown", &format!("This is {} ({} KB): the Browser shows text pages only.", a.content_type, kb))
        };
        self.finish_web(u, d, a.status, nav);
    }

    fn finish_web(&mut self, u: String, mut d: Doc, status: u16, nav: Nav) {
        if status >= 400 {
            d.blocks.insert(0, format!("**The site answered {}.**", status));
            if d.title.is_empty() {
                d.title = format!("Error {}", status);
            }
        }
        if d.blocks.is_empty() {
            d.text("The page is empty.");
        }
        self.arrive(u, d, nav);
    }

    /// An HTML page with its styles: its tree, then its linked sheets fetched (those not
    /// kept from earlier pages), then shown.
    fn styled(&mut self, u: String, text: &str, status: u16, nav: Nav) {
        let tree = dom::parse(text);
        if tree.cut {
            let d = html::to_doc(&u, text); // too many elements: read as it goes
            return self.finish_web(u, d, status, nav);
        }
        let mut todo: Vec<(String, bool)> = Vec::new();
        if css_on() {
            let (_, links) = css::sheets_in(&tree, &u);
            todo.extend(links.into_iter().filter(|l| l.starts_with("http")).take(SHEETS_MAX).map(|l| (l, false)));
        }
        let scripts = self.js_on(&u);
        if scripts {
            todo.extend(js::script_urls(&tree, &u).into_iter().map(|l| (l, true)));
        }
        let w = StylesWait { id: -1, dom: tree, status, todo, got: Vec::new(), scripts };
        self.next_sheet(u, w, nav);
    }

    /// Fetches the next sheet still needed, or shows the page when all are in.
    fn next_sheet(&mut self, u: String, mut w: StylesWait, nav: Nav) {
        while w.got.len() < w.todo.len() {
            let (want, script) = &w.todo[w.got.len()];
            if let Some(i) = self.sheets.iter().position(|(a, _)| a == want) {
                let kept = self.sheets.remove(i);
                w.got.push(kept.1.clone());
                self.sheets.push(kept); // the most recent last
                continue;
            }
            let max = if *script { js::SCRIPT_MAX } else { SHEET_MAX };
            let words = if *script { "Loading scripts..." } else { "Loading styles..." };
            match Request::get(want).max_bytes(max).send() {
                Ok(id) => {
                    w.id = id;
                    self.status(words);
                    self.loading = Some((Loading::Styles(w), u, nav));
                    return;
                }
                Err(_) => w.got.push(String::new()),
            }
        }
        let mut sheet = css::Sheet::default();
        let mut code: Vec<(String, String)> = Vec::new();
        for ((addr, script), t) in w.todo.iter().zip(w.got.iter_mut()) {
            if *script {
                code.push((addr.clone(), core::mem::take(t)));
            } else {
                sheet.add(t);
            }
        }
        let status = w.status;
        let StylesWait { dom: tree, scripts, got, .. } = w;
        drop(got);
        let mut engine = None;
        let tree = if scripts {
            self.status("Running scripts...");
            match js::Engine::new(tree, &u) {
                Some(mut e) => {
                    e.run(&mut PdaHost, &|a| code.iter().find(|(c, _)| c == a).map(|(_, t)| t.clone()));
                    engine = Some(e);
                    None
                }
                None => None, // no memory for scripts: the page without them
            }
        } else {
            Some(tree)
        };
        drop(code);
        let empty = dom::Dom::new();
        let shown = match (&engine, &tree) {
            (Some(e), _) => &e.dom,
            (None, Some(t)) => t,
            (None, None) => &empty,
        };
        if css_on() {
            let (inline, _) = css::sheets_in(shown, &u);
            sheet.add(&inline);
        }
        let d = self.render(&u, shown, &sheet, engine.as_ref());
        self.status("");
        self.finish_web(u, d, status, nav);
        if let Some(e) = engine {
            let errors = e.errors.len();
            self.engine = Some(e);
            self.sheet = Some(sheet);
            if errors > 0 {
                self.status(&format!("{} script error{}", errors, if errors == 1 { "" } else { "s" }));
            }
            self.after_scripts();
        }
    }

    /// A tree as the page's text: its styles if page styles are on, scripted elements as links.
    fn render(&self, u: &str, tree: &dom::Dom, sheet: &css::Sheet, engine: Option<&js::Engine>) -> Doc {
        let styles = if css_on() { Some(css::compute(tree, sheet)) } else { None };
        let acts: Option<BTreeSet<usize>> = engine.map(|e| e.actions());
        let mut d = html::tree_to_doc(u, tree, styles.as_deref(), engine.is_some(), acts.as_ref());
        if d.blocks.is_empty() {
            d.text("The page is empty.");
        }
        d
    }

    /// Whether scripts run on `u`'s site: its own choice, else the setting.
    fn js_on(&self, u: &str) -> bool {
        let h = host_of(u);
        match self.js_sites.iter().find(|(s, _)| *s == h) {
            Some((_, v)) => v == "on",
            None => pda::api_version().1 >= 19 && settings::switch("js"),
        }
    }

    /// After scripts ran: where they asked to go, the page again if they changed it, and the
    /// next timer.
    fn after_scripts(&mut self) {
        let Some(e) = self.engine.as_mut() else {
            return;
        };
        if let Some(to) = e.navigate.take() {
            return self.go(&to, Nav::New);
        }
        let hist = core::mem::take(&mut e.history);
        if hist != 0 {
            let id = if hist < 0 { BACK } else { FWD };
            return self.event(&Event::Control { id, value: 0, x: 0 });
        }
        if e.take_changed() {
            let e = self.engine.as_ref().unwrap();
            let empty = css::Sheet::default();
            let d = self.render(&self.page.url, &e.dom, self.sheet.as_ref().unwrap_or(&empty), Some(e));
            let title = d.title.clone();
            self.page.doc = d;
            let parts = self.page.doc.parts().len().max(1);
            self.page.part = self.page.part.min(parts - 1);
            let _ = ctl::set_long_text(VIEW, &self.page.doc.part_text(self.page.part));
            ctl::draw(VIEW);
            if !title.is_empty() {
                pda::title(&title);
            }
        }
        let next = self.engine.as_ref().and_then(|e| e.next_timer_ms(pda::time::millis()));
        pda::set_timer(next.map(|ms| ms.max(TIMER_MIN_MS)));
    }

    /// A tap on a scripted element: its handlers, then its link if they let it.
    fn tap_action(&mut self, n: usize) {
        let Some(e) = self.engine.as_mut() else {
            return;
        };
        let c = e.click(&mut PdaHost, n);
        let href = if c.default && e.dom.tag(n) == Some("a") { e.dom.attr(n, "href").map(|h| h.trim().to_string()) } else { None };
        if let Some(h) = href.filter(|h| !h.is_empty() && !h.starts_with('#') && !h.starts_with("javascript:")) {
            let to = url::resolve(&self.page.url, &h);
            return self.go(&to, Nav::New);
        }
        self.after_scripts();
    }

    /// Page, JavaScript on This Site...: the site's own choice over the setting.
    fn js_site_menu(&mut self) {
        let h = host_of(&self.page.url);
        if h.is_empty() || self.page.url == START {
            return dialog::status(Some("Open a web page first."), 0);
        }
        let main = pda::api_version().1 >= 19 && settings::switch("js");
        let items = [
            format!("As the setting says ({})", if main { "on" } else { "off" }),
            format!("On for {}", h),
            format!("Off for {}", h),
        ];
        let now = match self.js_sites.iter().find(|(s, _)| *s == h) {
            Some((_, v)) if v == "on" => 1,
            Some(_) => 2,
            None => 0,
        };
        let Some(i) = dialog::choose("JavaScript on This Site", &items, Some(now)) else {
            return;
        };
        self.js_sites.retain(|(s, _)| *s != h);
        if i > 0 {
            self.js_sites.push((h, if i == 1 { "on" } else { "off" }.to_string()));
        }
        write_list("js_sites.txt", &self.js_sites);
        if i != now {
            let u = self.page.url.clone();
            self.go(&u, Nav::Reload);
        }
    }

    fn sheet_done(&mut self, id: i32) {
        let Some((Loading::Styles(mut w), u, nav)) = self.loading.take() else {
            return;
        };
        let a = net::answer(id);
        net::close(id);
        let text = match a {
            Ok(a) if a.error.is_none() && a.status < 400 => html::decode(&a.body, &a.content_type),
            _ => String::new(), // a sheet that did not come: the page without it
        };
        let (addr, script) = w.todo[w.got.len()].clone();
        if !text.is_empty() && !script {
            if self.sheets.len() >= SHEET_CACHE {
                self.sheets.remove(0);
            }
            self.sheets.push((addr, text.clone()));
        }
        w.got.push(text);
        self.next_sheet(u, w, nav);
    }

    fn gemini_news(&mut self, id: i32, news: News) {
        let Some((Loading::Gemini { id: gid, data, .. }, ..)) = self.loading.as_mut() else {
            return;
        };
        if *gid != id {
            return;
        }
        let err = match news {
            News::Open(Ok(())) => {
                let u = match &self.loading {
                    Some((Loading::Gemini { url, .. }, ..)) => url.clone(),
                    _ => return,
                };
                let _ = net::write(id, format!("{}\r\n", u).as_bytes());
                return;
            }
            News::Data => {
                let mut buf = [0u8; 2048];
                while let Ok(n @ 1..) = net::read(id, &mut buf) {
                    if data.len() + n > BODY_MAX as usize {
                        break;
                    }
                    data.extend_from_slice(&buf[..n]);
                }
                return;
            }
            News::Open(Err(e)) | News::Closed(Some(e)) => Some(e),
            News::Closed(None) => None,
            _ => return,
        };
        net::disconnect(id);
        let Some((Loading::Gemini { url: u, data, redirects, .. }, _, nav)) = self.loading.take() else {
            return;
        };
        self.status("");
        if let Some(e) = err {
            return self.arrive(u, error_doc("Not loaded", net_words(e)), nav);
        }
        let text = String::from_utf8_lossy(&data);
        let (head, body) = text.split_once('\n').unwrap_or((&text, ""));
        let head = head.trim_end_matches('\r');
        let (status, meta) = match head.get(..2) {
            Some(s) if s.bytes().all(|c| c.is_ascii_digit()) => (s, head[2..].trim()),
            _ => ("", head),
        };
        match status.as_bytes().first() {
            Some(b'1') => {
                // input: ask, and send it as the query
                let prompt = if meta.is_empty() { "Type something" } else { meta };
                let secret = status == "11";
                let input = if secret { dialog::Input::Password } else { dialog::Input::Text };
                if let Some(q) = dialog::prompt("Browser", &fold(prompt), "", input, 255) {
                    let nu = url::with_query(&u, &q);
                    if self.gemini(&nu, redirects, nav).is_ok() {
                        self.status("Loading...");
                    }
                }
            }
            Some(b'2') => {
                let d = if meta.is_empty() || meta.starts_with("text/gemini") {
                    gem::to_doc(&u, body)
                } else if meta.starts_with("text/") {
                    Doc::from_plain(String::new(), body)
                } else {
                    error_doc("Not shown", &format!("This is {}: the Browser shows text pages only.", meta))
                };
                self.arrive(u, d, nav);
            }
            Some(b'3') if redirects < REDIRECTS_MAX => {
                let nu = url::resolve(&u, meta);
                if url::scheme(&nu).as_deref() == Some("gemini") && self.gemini(&nu, redirects + 1, nav).is_ok() {
                    self.status("Loading...");
                } else {
                    self.go(&nu, nav);
                }
            }
            Some(b'3') => self.arrive(u, error_doc("Not loaded", net_words(NetError::Redirects)), nav),
            Some(b'4' | b'5' | b'6') => {
                let why = match status {
                    "44" => "The capsule is busy: try again in a while.",
                    "51" => "The capsule has no such page.",
                    "52" => "That page is gone.",
                    "59" => "The capsule could not understand the address.",
                    s if s.starts_with('6') => "The capsule wants a client certificate, which the Browser does not have.",
                    _ => "The capsule could not give the page.",
                };
                let mut d = error_doc("Not loaded", why);
                if !meta.is_empty() {
                    d.text(&format!("It said: {} ({})", meta, status));
                }
                self.arrive(u, d, nav);
            }
            _ => self.arrive(u, error_doc("Not loaded", "The capsule's answer could not be read."), nav),
        }
    }

    fn choose_page(&self, title: &str, list: &[(String, String)]) -> Option<usize> {
        let items: Vec<String> = list.iter().map(|(_, t)| t.clone()).collect();
        dialog::choose(title, &items, None)
    }

    fn menu(&mut self, id: u16) {
        self.pics.close(); // the page again, whatever the menu item does
        match id {
            M_ARTICLE => {
                self.article = !self.article;
                let u = self.page.url.clone();
                if matches!(url::scheme(&u).as_deref(), Some("http" | "https")) {
                    self.go(&u, Nav::Reload);
                    if !self.article && self.loading.is_some() {
                        self.note = Some("Whole page");
                    }
                } else {
                    dialog::status(Some(if self.article { "Article View on, for web pages" } else { "Article View off" }), 0);
                }
            }
            M_RELOAD => {
                let u = self.page.url.clone();
                self.go(&u, Nav::Reload);
            }
            M_STOP => self.stop(),
            M_FIND => {
                let _ = ctl::find_bar(VIEW);
            }
            M_SAVE => {
                if self.page.url == START || self.page.doc.title == "Not loaded" {
                    return dialog::status(Some("Open a page first."), 0);
                }
                let t = if self.page.doc.title.is_empty() { url::short(&self.page.url).to_string() } else { self.page.doc.title.clone() };
                let msg = match fs::save_document(DocKind::Book, &t, ".md", self.page.doc.plain_text(&self.page.url)) {
                    Ok(name) => format!("Saved for Reader as {}", name),
                    Err(pda::Error::NotFound) => "Not saved: there is no card.".to_string(),
                    Err(pda::Error::Invalid) => "Not saved: this system is too old.".to_string(),
                    Err(_) => "Not saved: the card may be full.".to_string(),
                };
                dialog::status(Some(&msg), 3000);
            }
            M_COPY_URL | M_SEND => {
                let p = &self.page;
                if p.url == START {
                    return dialog::status(Some("Open a page first."), 0);
                }
                if id == M_COPY_URL {
                    dialog::clipboard_set(&p.url);
                    return dialog::status(Some("Address copied"), 0);
                }
                let text = if p.doc.title.is_empty() { p.url.clone() } else { format!("{}\n{}", p.doc.title, p.url) };
                match pda::handoff::share(&text) {
                    Err(pda::Error::NotFound) => dialog::status(Some("No app takes it."), 0),
                    Err(_) => dialog::status(Some("This system is too old to send it."), 0),
                    Ok(_) => {} // sent, or the user chose none
                }
            }
            M_BOOKMARK => {
                let p = &self.page;
                if p.url == START {
                    return dialog::status(Some("Open a page first."), 0);
                }
                if self.bookmarks.iter().any(|(u, _)| *u == p.url) {
                    return dialog::status(Some("Already a bookmark."), 0);
                }
                if self.bookmarks.len() >= BOOKMARKS_MAX {
                    return dialog::status(Some("100 bookmarks: delete one first."), 0);
                }
                let t = if p.doc.title.is_empty() { url::short(&p.url).to_string() } else { p.doc.title.clone() };
                self.bookmarks.push((p.url.clone(), t));
                write_list("bookmarks.txt", &self.bookmarks);
                dialog::status(Some("Bookmarked"), 0);
            }
            M_HOME => {
                let h = self.home.clone();
                self.go(&h, Nav::New);
            }
            M_BOOKMARKS => {
                if self.bookmarks.is_empty() {
                    return dialog::status(Some("No bookmarks yet."), 0);
                }
                if let Some(i) = self.choose_page("Bookmarks", &self.bookmarks) {
                    let u = self.bookmarks[i].0.clone();
                    self.go(&u, Nav::New);
                }
            }
            M_DEL_BOOKMARK => {
                if self.bookmarks.is_empty() {
                    return dialog::status(Some("No bookmarks yet."), 0);
                }
                if let Some(i) = self.choose_page("Delete Bookmark", &self.bookmarks) {
                    let q = format!("Delete the bookmark \"{}\"?", self.bookmarks[i].1);
                    if pda::alert(AlertKind::Confirm, "Delete Bookmark", &q, "Delete|Cancel") == Some(0) {
                        self.bookmarks.remove(i);
                        write_list("bookmarks.txt", &self.bookmarks);
                        if self.page.url == START {
                            self.go(START, Nav::Reload);
                        }
                    }
                }
            }
            M_HISTORY => {
                if self.history.is_empty() {
                    return dialog::status(Some("No pages yet."), 0);
                }
                if let Some(i) = self.choose_page("History", &self.history) {
                    let u = self.history[i].0.clone();
                    self.go(&u, Nav::New);
                }
            }
            M_CLEAR_HISTORY => {
                if pda::alert(AlertKind::Confirm, "Clear History", "Forget the pages you have opened?", "Clear|Cancel") == Some(0) {
                    self.history.clear();
                    self.back.clear();
                    self.fwd.clear();
                    let _ = fs::remove("history.txt");
                    if self.page.url == START {
                        self.go(START, Nav::Reload);
                    } else {
                        self.show_page();
                    }
                }
            }
            M_SET_HOME => {
                if self.page.url == START {
                    return dialog::status(Some("Open a page first."), 0);
                }
                self.home = self.page.url.clone();
                let _ = fs::write("home.txt", &self.home);
                dialog::status(Some("This page is the home page."), 0);
            }
            M_START_HOME => {
                self.home = START.to_string();
                let _ = fs::remove("home.txt");
                dialog::status(Some("The start page is the home page."), 0);
            }
            M_COOKIES => {
                net::clear_cookies();
                dialog::status(Some("Cookies forgotten"), 0);
            }
            M_JS_SITE => self.js_site_menu(),
            M_SPEAK => self.read_aloud(),
            M_PREFS => {
                if !settings::open() {
                    return;
                }
                if self.page.url != START {
                    let u = self.page.url.clone();
                    self.go(&u, Nav::Reload);
                }
            }
            M_ABOUT => {
                pda::alert(
                    AlertKind::Info,
                    "About Browser",
                    "Browser 1.5 shows web pages as text, their pictures (PNG and JPEG) when you tap them, following their styles where they change the text, filling in their forms, showing only their article if you ask, and running their scripts if you let it, and reads Gemini capsules and Gopher holes. Scripts run in Duktape (MIT licence, duktape.org).",
                    "OK",
                );
            }
            _ => {}
        }
    }

    fn link(&mut self, n: i32) {
        let Some(t) = ctl::link(VIEW, n) else {
            return;
        };
        if let Some(f) = t.strip_prefix("f:") {
            let f = f.to_string();
            return self.form_tap(&f);
        }
        if let Some(p) = t.strip_prefix("p:").and_then(|p| p.parse().ok()) {
            self.stop_reading(); // another part, chosen
            self.page.part = p;
            let _ = ctl::set_long_text(VIEW, &self.page.doc.part_text(p));
            ctl::draw(VIEW);
        } else if let Some(u) = t.strip_prefix("l:").and_then(|i| i.parse::<usize>().ok()).and_then(|i| self.page.doc.links.get(i)).cloned() {
            if let Some(p) = picview::target(&u) {
                let p = p.to_string();
                return self.picture(&p);
            }
            if let Some(n) = u.strip_prefix("js:").and_then(|n| n.parse::<usize>().ok()) {
                return self.tap_action(n);
            }
            if let Some(code) = u.strip_prefix("javascript:") {
                if let Some(e) = self.engine.as_mut() {
                    e.run_url(&mut PdaHost, code);
                }
                return self.after_scripts();
            }
            self.go(&u, Nav::New);
        }
    }
}

impl App for Browser {
    fn start() -> Self {
        pda::title("Browser");
        let s = pda::screen();
        for (m, id, label, key) in [
            ("Page", M_RELOAD, "Reload", Some('R')),
            ("Page", M_STOP, "Stop", None),
            ("Page", M_FIND, "Find...", Some('F')),
            ("Page", M_BOOKMARK, "Add Bookmark", Some('D')),
            ("Page", M_SAVE, "Save for Reader", None),
            ("Page", M_COPY_URL, "Copy Address", None),
            ("Page", M_SEND, "Send Page...", None),
            ("Page", M_SPEAK, "Read Aloud", None),
            ("Page", M_JS_SITE, "JavaScript on This Site...", None),
            ("Page", M_ARTICLE, "Article View", None),
            ("Go", M_HOME, "Home", None),
            ("Go", M_BOOKMARKS, "Bookmarks...", Some('B')),
            ("Go", M_HISTORY, "History...", Some('H')),
            ("Go", M_DEL_BOOKMARK, "Delete Bookmark...", None),
            ("Go", M_CLEAR_HISTORY, "Clear History...", None),
            ("Options", M_SET_HOME, "Use Page as Home", None),
            ("Options", M_START_HOME, "Use Start Page as Home", None),
            ("Options", M_PREFS, "Preferences...", None),
            ("Options", M_COOKIES, "Forget Cookies", None),
            ("Options", M_ABOUT, "About Browser", None),
        ] {
            let _ = pda::menu::add(m, id, label, key);
        }
        let h = Font::Std.height() + 4;
        let _ = ctl::field(URL_F, Rect::new(2, 18, s.width - 36, h), 1000, "", 0);
        button(GO, s.width - 30, 17, "Go");
        // without a pen the ring around the field is always there: it needs two rows more
        let top = if pda::feature(pda::Feature::Touch).is_some() { 34 } else { 37 };
        let _ = ctl::add(VIEW, Kind::TextView, Rect::new(0, top, s.width, s.height - 22 - top), "", 0);
        let y = s.height - 18;
        let wh = button(HOME_B, 4, y, "Home");
        let wb = button(BACK, 8 + wh, y, "Back");
        let wf = button(FWD, 12 + wh + wb, y, "Forward");
        let sx = 16 + wb + wf + wh;
        let _ = ctl::add(STATUS, Kind::Label, Rect::new(sx, y + 2, s.width - sx - 2, Font::Small.height()), "", 0);
        let _ = ctl::set_font(STATUS, Font::Small);
        let home = fs::read_to_string("home.txt").ok().map(|h| h.trim().to_string()).filter(|h| !h.is_empty()).unwrap_or_else(|| START.to_string());
        let mut b = Browser {
            page: Page { url: START.to_string(), doc: Doc::default(), part: 0 },
            back: Vec::new(),
            fwd: Vec::new(),
            loading: None,
            bookmarks: read_list("bookmarks.txt"),
            history: read_list("history.txt"),
            home,
            sheets: Vec::new(),
            engine: None,
            sheet: None,
            js_sites: read_list("js_sites.txt"),
            pics: picview::Viewer::new(PIC_VIEW, PIC_DONE),
            article: false,
            note: None,
            kept: Vec::new(),
            reading: None,
        };
        b.page.doc = b.start_doc();
        b.show_page();
        if b.home != START {
            let h = b.home.clone();
            b.go(&h, Nav::Reload);
        }
        b
    }

    fn event(&mut self, e: &Event) {
        match *e {
            Event::Net { id, news: News::Done(_) } if self.pics.fetching() == Some(id) => {
                self.picture_done(id);
            }
            Event::Control { id, .. } if self.pics.control(id) => {}
            Event::Net { id, news: News::Done(_) } => {
                if let Some((Loading::Web(lid), ..)) = &self.loading {
                    if *lid == id {
                        let Some((_, u, nav)) = self.loading.take() else { return };
                        return self.web_done(id, u, nav);
                    }
                }
                if let Some((Loading::Styles(w), ..)) = &self.loading {
                    if w.id == id {
                        return self.sheet_done(id);
                    }
                }
                net::close(id);
            }
            Event::Net { id, news } => match self.loading {
                Some((Loading::Gopher { .. }, ..)) => self.gopher_news(id, news),
                _ => self.gemini_news(id, news),
            },
            Event::Control { id: GO, .. } => match url::from_typed(&ctl::field_text(URL_F)) {
                Some(u) => self.go(&u, Nav::New),
                None => dialog::status(Some("Type an address, such as example.org"), 0),
            },
            Event::Control { id: VIEW, value, .. } => self.link(value),
            Event::Control { id: BACK, .. } => {
                // the stacks move when the page has come (arrive)
                if let Some(u) = self.back.last().cloned() {
                    self.go(&u, Nav::Back);
                }
            }
            Event::Control { id: FWD, .. } => {
                if let Some(u) = self.fwd.last().cloned() {
                    self.go(&u, Nav::Forward);
                }
            }
            Event::Control { id: HOME_B, .. } => self.menu(M_HOME),
            Event::Char('\n') => {
                if ctl::focused() == Some(URL_F) {
                    self.event(&Event::Control { id: GO, value: 0, x: 0 });
                }
            }
            Event::Menu(id) => self.menu(id),
            Event::Speech(n) => self.speech_news(n),
            Event::Timer => {
                if let Some(e) = self.engine.as_mut() {
                    e.run_timers(&mut PdaHost);
                    self.after_scripts();
                }
            }
            _ => {}
        }
    }
}

pda::app!(Browser);
