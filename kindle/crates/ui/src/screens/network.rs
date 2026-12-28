//! Wi-Fi, SSH and the catalogues that books are got from.

use super::parts::{label_text, ready};
use super::{Build, Page};
use crate::canvas::{PALE, Rect};
use crate::data::{Action, Key, List, Purpose, Shows};
use crate::icons::{self, Icon};
use crate::widgets::{Act, Kind, Node, Row, Tail, height_of, row_button};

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
        self.switch("SSH server", "Off until you turn it on", Key::Ssh, 110);
        let mut login = Row::new("Login");
        login.sub = "Keys only. Passwords are always refused.".into();
        login.value = "Key only".into();
        self.row(login, None, 110);
        self.simple("Port", &d.get(Key::SshPort).int().to_string(), None);
        let mut keys = Row::new("Allowed keys");
        keys.sub = "Read from the authorized_keys file".into();
        let count = d.get(Key::SshKeys).int();
        keys.value = format!("{count} key{}", if count == 1 { "" } else { "s" });
        self.row(keys, None, 110);
        self.switch("Turn off when the app closes", "", Key::SshStopOnExit, 110);
        self.para(
            "Turning SSH on opens only its own port. Turning it off or closing the app closes it.",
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

    pub(super) fn catalogues(&mut self) {
        self.head("Get books", true);
        let d = self.data;
        for i in 0..d.get(Key::CatalogueCount).count() {
            let mut row = Row::new(d.get(Key::CatalogueName(i)).text());
            row.sub = d.get(Key::CatalogueNote(i)).text().into();
            row.chevron = true;
            self.row(row, Some(Act::Do(Action::OpenCatalogue(i))), 110);
        }
        let mut add = Row::new("Add a catalogue…");
        add.icon = Some(Icon(&icons::PLUS));
        self.row(add, Some(Act::Do(Action::AddCatalogue)), 110);
    }

    pub(super) fn catalogue(&mut self) {
        let d = self.data;
        self.head_beside(d.get(Key::CatalogueTitle).text(), true, 106);
        let search = Act::Open(Page::TextEntry(Purpose::CatalogueSearch));
        let side = self.s(106);
        let x = self.w() - side - self.s(18);
        let area = Rect::new(x, self.s(83), side, side);
        self.layout
            .fixed
            .push(Node::new(area, Kind::Icon(Icon(&icons::SEARCH), self.s(64))).act(search));
        let count = d.get(Key::ResultCount).count();
        self.list(List::Results, count, 190, Self::result);
    }

    fn result(&mut self, i: usize) {
        let d = self.data;
        let side = self.s(106);
        let margin = self.s(50);
        let width = self.wide - 2 * margin;
        let cover = Rect::new(margin, 0, self.s(104), self.s(156));
        let right = margin + width;
        let state = d.get(Key::ResultState(i)).int();
        let wide = match state {
            1 | 2 => self.s(200),
            3 => self.s(240),
            4 => self.s(230),
            _ => self.s(150),
        };
        let x = cover.right() + self.s(28);
        let free = right - wide - self.s(28) - x;
        let mut texts = Vec::new();
        for (text, px, lines) in [
            (ready(d.get(Key::ResultTitle(i))), 40, 2),
            (d.get(Key::ResultNote(i)).text(), 32, 1),
        ] {
            let style = self.look.text(px);
            let shaped = self.fonts.wrap(text, style, free as f32, lines);
            let high = height_of(&shaped, 1.35 * style.px).ceil() as i32;
            texts.push((text, px, lines, high));
        }
        let words: i32 = texts.iter().map(|t| t.3).sum();
        let height = self.s(190).max(words + self.s(32));
        let line = Rect::new(margin, height - self.s(4), width, self.s(4).max(1));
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
                let glyph = self.s(64);
                let at = Rect::new(place.x, place.y, glyph, side);
                nodes.push(Node::new(at, Kind::Icon(Icon(icon), glyph)));
                let free = wide - glyph - self.s(10);
                let text = Rect::new(at.right() + self.s(10), place.y, free, side);
                nodes.push(Node::new(text, label_text(&label, 40, 1)));
            }
            _ => {
                let (label, icon) = if state == 4 {
                    ("Retry", Some(Icon(&icons::DLFAIL)))
                } else {
                    ("Get", None)
                };
                let at = (right, 0, height - self.s(4));
                nodes.push(row_button(self.look, self.fonts, label, icon, at).act(fetch));
            }
        }
        self.push(height, nodes);
    }
}
