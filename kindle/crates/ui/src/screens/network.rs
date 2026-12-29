//! Wi-Fi, SSH and the book sources that books are got from.

use super::parts::{label_text, ready};
use super::{Build, ScreenId};
use crate::canvas::{PALE, Rect};
use crate::data::{Action, Key, List, Purpose, Shows};
use crate::icons::{self, Icon};
use crate::widgets::{Act, Kind, Node, Row, Tail, height_of, row_button};

/// A row with a switch, and the words about what a page cannot do.
const SWITCH_ROW: i32 = 110;
const NOTE_PX: i32 = 34;
const NOTE_ROOM: i32 = 20;

impl Build<'_> {
    pub(super) fn wifi(&mut self) {
        self.head("Wi-Fi", true);
        self.switch("Wi-Fi", "", Key::WifiOn, 110);
        let d = self.data;
        let note = d.get(Key::NetworkNote).text();
        if !note.is_empty() {
            self.aside(note, 34, 20, 20);
        }
        for i in 0..d.get(Key::NetworkCount).count() {
            let mut row = Row::new(d.get(Key::NetworkName(i)).text());
            row.one_line = true;
            row.icon = Some(icons::wifi(
                true,
                false,
                false,
                d.get(Key::NetworkBars(i)).int().max(1),
            ));
            row.value = d.get(Key::NetworkState(i)).text().into();
            row.bold = d.get(Key::NetworkConnected(i)).on();
            if d.get(Key::NetworkLocked(i)).on() {
                row.tail = Tail::Lock;
            }
            self.row(row, Some(Act::Do(Action::OpenNetwork(i))), 110);
        }
        let on = d.get(Key::WifiOn).on();
        if on && d.shows(Shows::Action(Action::ScanNetworks)) {
            let scanning = d.get(Key::NetworkScanning).on();
            let mut again = Row::new("Search again");
            again.icon = Some(Icon(&icons::SEARCH));
            if scanning {
                again.value = "Searching…".into();
            }
            again.off = scanning;
            self.row(again, Some(Act::Do(Action::ScanNetworks)), 110);
        }
        self.switch(
            "Stop searching after 2 minutes",
            "When no known network is near",
            Key::WifiStopSearching,
            110,
        );
        self.switch(
            "Turn Wi-Fi off after use",
            "Saves battery",
            Key::WifiOffAfterUse,
            110,
        );
        let hidden = "Hidden networks are joined in the Kindle's own settings.";
        self.aside(hidden, 32, 20, 10);
        let hint = d.get(Key::NetworkHint).text();
        if !hint.is_empty() {
            self.aside(hint, 32, 10, 20);
        }
    }

    pub(super) fn ssh(&mut self) {
        self.head("SSH", true);
        let d = self.data;
        let sub = "Off until you turn it on";
        if d.get(Key::SshBlocked).on() {
            let mut row = Row::new("SSH server");
            row.sub = sub.into();
            row.tail = Tail::Switch(false);
            self.row(row, None, SWITCH_ROW);
        } else {
            self.switch("SSH server", sub, Key::Ssh, SWITCH_ROW);
        }
        let note = d.get(Key::SshNote).text();
        if !note.is_empty() {
            self.para(note, NOTE_PX, false, NOTE_ROOM, NOTE_ROOM);
        }
        let mut login = Row::new("Login");
        login.sub = "Keys only. Passwords are always refused.".into();
        login.value = "Key only".into();
        self.row(login, None, 110);
        self.simple("Port", &d.get(Key::SshPort).int().to_string(), None);
        let mut keys = Row::new("Allowed keys");
        keys.sub = d.get(Key::SshKeysNote).text().into();
        let count = d.get(Key::SshKeys).int();
        keys.value = format!("{count} key{}", if count == 1 { "" } else { "s" });
        self.row(keys, None, 110);
        self.switch("Turn off when the app closes", "", Key::SshStopOnExit, 110);
        self.para(
            "Turning SSH on opens only its own port. Turning it off closes it.",
            34,
            false,
            30,
            0,
        );
        let address = d.get(Key::SshAddress).text();
        let text = if address.is_empty() {
            "When the server is on, the address to connect to is shown here. Wi-Fi must be on."
                .to_owned()
        } else {
            format!("Connect to {address}")
        };
        self.para(&text, 34, false, 30, 30);
    }

    pub(super) fn book_sources(&mut self) {
        self.head("Get books", true);
        let d = self.data;
        for i in 0..d.get(Key::BookSourceCount).count() {
            let mut row = Row::new(d.get(Key::BookSourceName(i)).text());
            row.sub = d.get(Key::BookSourceNote(i)).text().into();
            row.chevron = true;
            self.row(row, Some(Act::Do(Action::OpenBookSource(i))), 110);
        }
        let mut add = Row::new("Add a book source…");
        add.icon = Some(Icon(&icons::PLUS));
        self.row(add, Some(Act::Do(Action::AddBookSource)), 110);
    }

    pub(super) fn book_source(&mut self) {
        let d = self.data;
        self.head_beside(d.get(Key::BookSourceTitle).text(), true, 106);
        let search = Act::Open(ScreenId::TextEntry(Purpose::BookSourceSearch));
        let side = self.scaled(106);
        let x = self.screen_width() - side - self.scaled(18);
        let area = Rect::new(x, self.scaled(83), side, side);
        self.built
            .fixed
            .push(Node::new(area, Kind::Icon(Icon(&icons::SEARCH), self.scaled(64))).act(search));
        let count = d.get(Key::ResultCount).count();
        self.list(List::Results, count, 190, Self::result);
    }

    fn result(&mut self, i: usize) {
        let d = self.data;
        let side = self.scaled(106);
        let margin = self.scaled(50);
        let width = self.wide - 2 * margin;
        let cover = Rect::new(margin, 0, self.scaled(104), self.scaled(156));
        let right = margin + width;
        let state = d.get(Key::ResultState(i)).int();
        let wide = match state {
            1 | 2 => self.scaled(200),
            3 => self.scaled(240),
            4 => self.scaled(230),
            _ => self.scaled(150),
        };
        let x = cover.right() + self.scaled(28);
        let free = right - wide - self.scaled(28) - x;
        let mut texts = Vec::new();
        for (text, px, lines) in [
            (ready(d.get(Key::ResultTitle(i))), 40, 2),
            (d.get(Key::ResultNote(i)).text(), 32, 1),
        ] {
            let style = self.screen_size.text(px);
            let shaped = self.fonts.wrap(text, style, free as f32, lines);
            let high = height_of(&shaped, 1.35 * style.px).ceil() as i32;
            texts.push((text, px, lines, high));
        }
        let words: i32 = texts.iter().map(|t| t.3).sum();
        let height = self.scaled(190).max(words + self.scaled(32));
        let line = Rect::new(
            margin,
            height - self.scaled(4),
            width,
            self.scaled(4).max(1),
        );
        let mut nodes = vec![Node::new(line, Kind::Fill(PALE))];
        let cover = Rect::new(cover.x, (height - cover.h) / 2, cover.w, cover.h);
        nodes.push(Node::new(cover, Kind::Cover(i)));
        let mut y = (height - words) / 2;
        for (text, px, lines, high) in texts {
            let area = Rect::new(x, y, free, high);
            nodes.push(Node::new(area, label_text(text, px, lines)));
            y += high;
        }
        let place = Rect::new(right - wide, (height - side) / 2, wide, side);
        let fetch = Act::Do(Action::Download(i));
        match state {
            1..=3 => {
                let (icon, label) = match state {
                    1 => (&icons::DLDONE, "Saved".to_owned()),
                    2 => (
                        &icons::DLRUN,
                        format!("{}%", d.get(Key::ResultProgress(i)).int()),
                    ),
                    _ => (&icons::DLWAIT, "Waiting".to_owned()),
                };
                let glyph = self.scaled(64);
                let at = Rect::new(place.x, place.y, glyph, side);
                nodes.push(Node::new(at, Kind::Icon(Icon(icon), glyph)));
                let free = wide - glyph - self.scaled(10);
                let text = Rect::new(at.right() + self.scaled(10), place.y, free, side);
                nodes.push(Node::new(text, label_text(&label, 40, 1)));
            }
            _ => {
                let (label, icon) = if state == 4 {
                    ("Retry", Some(Icon(&icons::DLFAIL)))
                } else {
                    ("Get", None)
                };
                let at = (right, 0, height - self.scaled(4));
                nodes.push(row_button(self.screen_size, self.fonts, label, icon, at).act(fetch));
            }
        }
        self.push(height, nodes);
    }
}
