//! Pictures from the web for the Almanac's card apps (Browser, Feeds; the Wiki's from its
//! files through `Viewer::show_bytes`): a page's picture is
//! fetched only when the user asks (webtext writes each `<img>` as a link to `img:URL`),
//! kept in one file in the app's folder, and shown in the system's picture view (PNG and
//! baseline JPEG, dithered, with its zoom buttons and dragging) over the app's screen with a
//! Done button.
//!
//! The app gives the ids of a picture view and a button it does not use otherwise, passes
//! its network news to [`Viewer::net_done`] and its control news to [`Viewer::control`].
#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use pda::ctl::{self, Kind, Rect};
use pda::net::{self, NetError, Request};
use pda::{fs, Font};

/// The largest picture fetched (the system's picture view takes about 400 KB of decoded
/// picture; a bigger file is seldom a picture worth the wait).
pub const MAX_BYTES: u32 = 400 * 1024;
/// Where the picture shown is kept, in the app's folder (replaced by the next one).
pub const FILE: &str = "picture.tmp";

/// A link's target for a picture: `img:URL`, from webtext.
pub fn target(link: &str) -> Option<&str> {
    link.strip_prefix("img:")
}

/// What a file holds, by its first bytes: None for PNG and JPEG, else a short name to say
/// (the reasons fit the system's one-line status, about 35 characters).
pub fn unsupported(data: &[u8]) -> Option<&'static str> {
    if data.starts_with(b"\x89PNG") || data.starts_with(&[0xFF, 0xD8]) {
        return None;
    }
    Some(if data.starts_with(b"GIF8") {
        "a GIF picture"
    } else if data.len() >= 12 && &data[0..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        "a WebP picture"
    } else if data.len() >= 12 && &data[4..12] == b"ftypavif" {
        "an AVIF picture"
    } else if data.iter().take(256).any(|&b| b == b'<') {
        "a drawing or a page"
    } else {
        "an unknown kind of file"
    })
}

pub struct Viewer {
    view: u16,
    done: u16,
    fetching: Option<i32>,
    shown: bool,
    hidden: Vec<u16>,
    title_back: String,
}

impl Viewer {
    pub const fn new(view: u16, done: u16) -> Self {
        Viewer { view, done, fetching: None, shown: false, hidden: Vec::new(), title_back: String::new() }
    }

    /// The request being waited for.
    pub fn fetching(&self) -> Option<i32> {
        self.fetching
    }

    pub fn is_shown(&self) -> bool {
        self.shown
    }

    /// Starts fetching the picture at `url` (http or https).
    pub fn fetch(&mut self, url: &str) -> Result<(), String> {
        self.stop();
        match Request::get(url).max_bytes(MAX_BYTES).send() {
            Ok(id) => {
                self.fetching = Some(id);
                Ok(())
            }
            Err(pda::Error::Denied) => Err("Not fetched: no network for the app.".to_string()),
            Err(_) => Err("The picture was not fetched.".to_string()),
        }
    }

    pub fn stop(&mut self) {
        if let Some(id) = self.fetching.take() {
            net::close(id);
        }
    }

    /// A request finished. None if it was not this viewer's; else Ok once the picture is
    /// shown (the app's controls `hide` hidden, the title "Picture"; Done puts back
    /// `title_back`), or the reason it is not.
    pub fn net_done(&mut self, id: i32, hide: &[u16], title_back: &str) -> Option<Result<(), String>> {
        if self.fetching != Some(id) {
            return None;
        }
        self.fetching = None;
        let a = net::answer(id);
        net::close(id);
        Some(self.arrived(a, hide, title_back))
    }

    fn arrived(&mut self, a: pda::Result<net::Answer>, hide: &[u16], title_back: &str) -> Result<(), String> {
        let a = a.map_err(|_| "The picture was not fetched.".to_string())?;
        if let Some(e) = a.error {
            return Err(match e {
                NetError::TooBig => format!("Too big: over {} KB.", MAX_BYTES / 1024),
                NetError::Offline => "Not fetched: no network.".to_string(),
                _ => "The picture was not fetched.".to_string(),
            });
        }
        if a.status >= 400 {
            return Err(format!("Not fetched: error {}.", a.status));
        }
        if let Some(what) = unsupported(&a.body) {
            // only PNG and JPEG are read (the About box says so)
            return Err(format!("Not shown: {}.", what));
        }
        fs::write(FILE, &a.body).map_err(|_| "Not kept: the card may be full.".to_string())?;
        drop(a);
        self.show(hide, title_back);
        Ok(())
    }

    /// Shows a picture the app already has (from a file it reads, such as the Wiki's), as
    /// `net_done` does: Ok once shown, else the reason it is not.
    pub fn show_bytes(&mut self, data: &[u8], hide: &[u16], title_back: &str) -> Result<(), String> {
        self.stop();
        if data.len() > MAX_BYTES as usize {
            return Err(format!("Too big: over {} KB.", MAX_BYTES / 1024));
        }
        if let Some(what) = unsupported(data) {
            return Err(format!("Not shown: {}.", what));
        }
        fs::write(FILE, data).map_err(|_| "Not kept: the card may be full.".to_string())?;
        self.show(hide, title_back);
        Ok(())
    }

    fn show(&mut self, hide: &[u16], title_back: &str) {
        let s = pda::screen();
        let bh = Font::Std.height() + 4;
        let _ = ctl::remove(self.view);
        let _ = ctl::remove(self.done);
        for &id in hide {
            let _ = ctl::show(id, false);
        }
        self.hidden = hide.to_vec();
        self.title_back = title_back.to_string();
        let _ = ctl::add(self.view, Kind::Picture, Rect::new(0, 16, s.width, s.height - 16 - bh - 6), "", 0);
        let _ = ctl::set_picture(self.view, FILE);
        let w = pda::text_width(Font::Std, "Done") + 16;
        let _ = ctl::add(self.done, Kind::Button, Rect::new(4, s.height - bh - 2, w, bh), "Done", 0);
        self.shown = true;
        pda::title("Picture");
        pda::form_draw();
    }

    /// For an app that has cleared its controls (`ctl::clear`): nothing is shown any more
    /// and nothing is put back.
    pub fn forget(&mut self) {
        self.stop();
        self.shown = false;
        self.hidden.clear();
        let _ = fs::remove(FILE);
    }

    /// Puts the app's screen back.
    pub fn close(&mut self) {
        if !self.shown {
            return;
        }
        self.shown = false;
        let _ = ctl::clear_picture(self.view);
        let _ = ctl::remove(self.view);
        let _ = ctl::remove(self.done);
        let _ = fs::remove(FILE);
        for &id in &self.hidden {
            let _ = ctl::show(id, true);
        }
        self.hidden.clear();
        pda::title(&self.title_back);
        pda::form_draw();
    }

    /// Control news: true if it was the viewer's (Done closes it; the view's zoom changes
    /// need nothing).
    pub fn control(&mut self, id: u16) -> bool {
        if id == self.done && self.shown {
            self.close();
            return true;
        }
        id == self.view && self.shown
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds() {
        assert_eq!(unsupported(b"\x89PNG\r\n\x1a\n"), None);
        assert_eq!(unsupported(&[0xFF, 0xD8, 0xFF, 0xE0]), None);
        assert_eq!(unsupported(b"GIF89a"), Some("a GIF picture"));
        assert_eq!(unsupported(b"RIFF\0\0\0\0WEBPVP8 "), Some("a WebP picture"));
        assert_eq!(unsupported(b"<?xml version='1.0'?><svg>"), Some("a drawing or a page"));
        assert_eq!(target("img:https://a.test/b.png"), Some("https://a.test/b.png"));
        assert_eq!(target("https://a.test/"), None);
    }
}
