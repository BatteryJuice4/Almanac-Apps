//! The player's panel the Almanac's card apps show under their content while something plays
//! (Music, Bible): a line saying what plays, a slider for the place between the place now and
//! what is left, and five buttons: « (previous), back, Pause / Play, on, » (next). The back and
//! on buttons repeat while held, so holding them rewinds or fast-forwards. The app says what
//! the words and numbers are (times for a recording, verses for text read aloud) and what the
//! buttons do ([`Panel::button`]).
#![no_std]

extern crate alloc;

use alloc::string::String;

use pda::ctl::{self, Kind, Rect};
use pda::Font;

/// The panel's height, from the line to the buttons' bottom.
pub const HEIGHT: i32 = 52;

/// A button of the panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Previous,
    Back,
    PlayPause,
    On,
    Next,
}

/// The panel's controls: nine ids from `first` (the app uses none of them otherwise).
#[derive(Clone, Copy, Debug)]
pub struct Panel {
    pub first: u16,
}

impl Panel {
    pub const fn new(first: u16) -> Panel {
        Panel { first }
    }
    fn now(&self) -> u16 {
        self.first
    }
    fn pos(&self) -> u16 {
        self.first + 1
    }
    /// The slider's id: its control news is the place chosen.
    pub fn slider(&self) -> u16 {
        self.first + 2
    }
    fn left(&self) -> u16 {
        self.first + 3
    }
    fn id(&self, b: Button) -> u16 {
        self.first
            + match b {
                Button::Previous => 4,
                Button::Back => 5,
                Button::PlayPause => 6,
                Button::On => 7,
                Button::Next => 8,
            }
    }

    /// Which button a control id is, if one of the panel's.
    pub fn button(&self, id: u16) -> Option<Button> {
        [Button::Previous, Button::Back, Button::PlayPause, Button::On, Button::Next].into_iter().find(|&b| self.id(b) == id)
    }

    /// Adds the panel from `y` down, across the screen; `back` and `on` name those buttons
    /// ("-15s", "+30s"; "‹", "›").
    pub fn add(&self, y: i32, back: &str, on: &str) {
        let s = pda::screen();
        let sh = Font::Small.height();
        let _ = ctl::add(self.now(), Kind::Label, Rect::new(2, y, s.width - 4, sh), "", 0);
        let _ = ctl::set_font(self.now(), Font::Small);
        let ty = y + sh + 1;
        let _ = ctl::add(self.pos(), Kind::Label, Rect::new(2, ty + 1, 40, sh), "", 0);
        let _ = ctl::set_font(self.pos(), Font::Small);
        let _ = ctl::add(self.slider(), Kind::Slider, Rect::new(44, ty, s.width - 90, sh + 2), "", 0);
        let _ = ctl::add(self.left(), Kind::Label, Rect::new(s.width - 42, ty + 1, 40, sh), "", 0);
        let _ = ctl::set_font(self.left(), Font::Small);
        let buttons: [(Button, &str); 5] =
            [(Button::Previous, "\u{ab}"), (Button::Back, back), (Button::PlayPause, "Pause"), (Button::On, on), (Button::Next, "\u{bb}")];
        let play_w = pda::text_width(Font::Std, "Pause").max(pda::text_width(Font::Std, "Play")) + 12;
        let width = |b: Button, l: &str| if b == Button::PlayPause { play_w } else { (pda::text_width(Font::Std, l) + 12).max(30) };
        let total: i32 = buttons.iter().map(|&(b, l)| width(b, l)).sum::<i32>() + 4 * (buttons.len() as i32 - 1);
        let mut x = (s.width - total) / 2;
        let by = ty + sh + 4;
        for &(b, l) in buttons.iter() {
            let w = width(b, l);
            let k = if b == Button::Back || b == Button::On { Kind::Repeat } else { Kind::Button };
            let _ = ctl::add(self.id(b), k, Rect::new(x, by, w, Font::Std.height() + 4), l, 0);
            x += w + 4;
        }
    }

    /// What plays, and whether it plays (Pause) or waits (Play). Not drawn.
    pub fn set(&self, line: &str, playing: bool) {
        let _ = ctl::set_text(self.id(Button::PlayPause), if playing { "Pause" } else { "Play" });
        let _ = ctl::set_text(self.now(), line);
    }

    /// The place: the words either side of the slider and its value of `max`. Not drawn.
    pub fn set_place(&self, pos: &str, left: &str, value: u32, max: u32) {
        let _ = ctl::set_text(self.pos(), pos);
        let _ = ctl::set_text(self.left(), left);
        let _ = ctl::set_range(self.slider(), 0, max.max(1) as i32, 1);
        let _ = ctl::set_value(self.slider(), value.min(max.max(1)) as i32);
    }

    /// Draws what [`set`](Self::set) and [`set_place`](Self::set_place) changed.
    pub fn draw(&self) {
        for id in [self.id(Button::PlayPause), self.now(), self.pos(), self.slider(), self.left()] {
            ctl::draw(id);
        }
    }

    /// Draws the place only (each second).
    pub fn draw_place(&self) {
        for id in [self.pos(), self.slider(), self.left()] {
            ctl::draw(id);
        }
    }
}

/// "3:07" or "1:02:03" (ms).
pub fn mmss(ms: u32) -> String {
    let s = ms / 1000;
    if s >= 3600 {
        alloc::format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        alloc::format!("{}:{:02}", s / 60, s % 60)
    }
}

/// A recording's place: the time heard, the time left (a second started counts), the slider
/// in seconds.
pub fn time_place(position_ms: u32, length_ms: u32) -> (String, String, u32, u32) {
    let len = length_ms.max(position_ms);
    let left = if len > 0 { alloc::format!("-{}", mmss(len - position_ms + 999)) } else { String::new() };
    (mmss(position_ms), left, position_ms / 1000, len / 1000)
}

/// The speeds offered (percent).
pub const SPEEDS: [u32; 6] = [75, 100, 125, 150, 175, 200];

/// "1x", "1.25x", "0.75x".
pub fn speed_name(percent: u32) -> String {
    let (whole, part) = (percent / 100, percent % 100);
    if part == 0 {
        alloc::format!("{}x", whole)
    } else if part % 10 == 0 {
        alloc::format!("{}.{}x", whole, part / 10)
    } else {
        alloc::format!("{}.{:02}x", whole, part)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words() {
        assert_eq!(mmss(187_400), "3:07");
        assert_eq!(mmss(3_723_000), "1:02:03");
        assert_eq!(time_place(1050, 2000), (String::from("0:01"), String::from("-0:01"), 1, 2));
        assert_eq!(time_place(0, 0).1, "");
        assert_eq!(speed_name(75), "0.75x");
        assert_eq!(speed_name(150), "1.5x");
        assert_eq!(speed_name(200), "2x");
    }
}
