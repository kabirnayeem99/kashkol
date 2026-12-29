//! Wi-Fi, SSH and the book sources that books are got from.

use super::parts::{ROW_MARGIN, label_text, ready};
use super::{Build, ScreenId};
use crate::canvas::{PALE, Rect};
use crate::data::{Action, Key, List, Purpose, Shows};
use crate::icons::{self, Icon};
use crate::size::{self, height, icon, line, space, text as sizes};
use crate::widgets::{Act, Kind, Node, Row, Tail, height_of, row_button};

/// The words about what a page cannot do, and the room around words.
const NOTE_PX: i32 = 34;
const NOTE_ROOM: i32 = 20;
/// Less and more room than that, and the smaller words under the list.
const NEAR: i32 = 10;
const APART: i32 = 30;
const HINT_PX: i32 = 32;
/// A found book: how its download stands, as the data numbers it.
const SAVED: i64 = 1;
const FETCHING: i64 = 2;
const WAITING: i64 = 3;
const FAILED: i64 = 4;
/// The room at its right for that, by state.
const SAVED_WIDE: i32 = 200;
const WAITING_WIDE: i32 = 240;
const FAILED_WIDE: i32 = 230;
const GET_WIDE: i32 = 150;
/// Its row, its cover, the room between them and the words, and their sizes.
const RESULT_HIGH: i32 = 190;
const COVER: (i32, i32) = (104, 156);
const BESIDE_COVER: i32 = 28;
const TITLE_LINES: usize = 2;
const BOOK_NOTE_PX: i32 = 32;
/// The search button's top, under the status line.
const SEARCH_TOP: i32 = 83;

impl Build<'_> {
    pub(super) fn wifi(&mut self) {
        self.head("Wi-Fi", true);
        self.switch("Wi-Fi", "", Key::WifiOn, height::ROW);
        let d = self.data;
        let note = d.get(Key::NetworkNote).text();
        if !note.is_empty() {
            self.aside(note, NOTE_PX, NOTE_ROOM, NOTE_ROOM);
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
            self.row(row, Some(Act::Do(Action::OpenNetwork(i))), height::ROW);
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
            self.row(again, Some(Act::Do(Action::ScanNetworks)), height::ROW);
        }
        self.switch(
            "Stop searching after 2 minutes",
            "When no known network is near",
            Key::WifiStopSearching,
            height::ROW,
        );
        self.switch(
            "Turn Wi-Fi off after use",
            "Saves battery",
            Key::WifiOffAfterUse,
            height::ROW,
        );
        let hidden = "Hidden networks are joined in the Kindle's own settings.";
        self.aside(hidden, HINT_PX, NOTE_ROOM, NEAR);
        let hint = d.get(Key::NetworkHint).text();
        if !hint.is_empty() {
            self.aside(hint, HINT_PX, NEAR, NOTE_ROOM);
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
            self.row(row, None, height::ROW);
        } else {
            self.switch("SSH server", sub, Key::Ssh, height::ROW);
        }
        let note = d.get(Key::SshNote).text();
        if !note.is_empty() {
            self.para(note, NOTE_PX, false, NOTE_ROOM, NOTE_ROOM);
        }
        let mut login = Row::new("Login");
        login.sub = "Keys only. Passwords are always refused.".into();
        login.value = "Key only".into();
        self.row(login, None, height::ROW);
        self.simple("Port", &d.get(Key::SshPort).int().to_string(), None);
        let mut keys = Row::new("Allowed keys");
        keys.sub = d.get(Key::SshKeysNote).text().into();
        let count = d.get(Key::SshKeys).int();
        keys.value = format!("{count} key{}", if count == 1 { "" } else { "s" });
        self.row(keys, None, height::ROW);
        self.switch(
            "Turn off when the app closes",
            "",
            Key::SshStopOnExit,
            height::ROW,
        );
        self.para(
            "Turning SSH on opens only its own port. Turning it off closes it.",
            NOTE_PX,
            false,
            APART,
            0,
        );
        let address = d.get(Key::SshAddress).text();
        let text = if address.is_empty() {
            "When the server is on, the address to connect to is shown here. Wi-Fi must be on."
                .to_owned()
        } else {
            format!("Connect to {address}")
        };
        self.para(&text, NOTE_PX, false, APART, APART);
    }

    pub(super) fn book_sources(&mut self) {
        self.head("Get books", true);
        let d = self.data;
        for i in 0..d.get(Key::BookSourceCount).count() {
            let mut row = Row::new(d.get(Key::BookSourceName(i)).text());
            row.sub = d.get(Key::BookSourceNote(i)).text().into();
            row.chevron = true;
            self.row(row, Some(Act::Do(Action::OpenBookSource(i))), height::ROW);
        }
        let mut add = Row::new("Add a book source…");
        add.icon = Some(Icon(&icons::PLUS));
        self.row(add, Some(Act::Do(Action::AddBookSource)), height::ROW);
    }

    pub(super) fn book_source(&mut self) {
        let d = self.data;
        self.head_beside(d.get(Key::BookSourceTitle).text(), true, height::TOUCH);
        let search = Act::Open(ScreenId::TextEntry(Purpose::BookSourceSearch));
        let side = self.scaled(height::TOUCH);
        let x = self.screen_width() - side - self.scaled(size::EDGE);
        let area = Rect::new(x, self.scaled(SEARCH_TOP), side, side);
        self.built.fixed.push(
            Node::new(
                area,
                Kind::Icon(Icon(&icons::SEARCH), self.scaled(icon::ARROW)),
            )
            .act(search),
        );
        let count = d.get(Key::ResultCount).count();
        self.list(List::Results, count, RESULT_HIGH, Self::result);
    }

    fn result(&mut self, i: usize) {
        let d = self.data;
        let side = self.scaled(height::TOUCH);
        let margin = self.scaled(ROW_MARGIN);
        let width = self.wide - 2 * margin;
        let cover = Rect::new(margin, 0, self.scaled(COVER.0), self.scaled(COVER.1));
        let right = margin + width;
        let state = d.get(Key::ResultState(i)).int();
        let wide = match state {
            SAVED | FETCHING => self.scaled(SAVED_WIDE),
            WAITING => self.scaled(WAITING_WIDE),
            FAILED => self.scaled(FAILED_WIDE),
            _ => self.scaled(GET_WIDE),
        };
        let x = cover.right() + self.scaled(BESIDE_COVER);
        let free = right - wide - self.scaled(BESIDE_COVER) - x;
        let mut texts = Vec::new();
        for (text, px, lines) in [
            (ready(d.get(Key::ResultTitle(i))), sizes::BODY, TITLE_LINES),
            (d.get(Key::ResultNote(i)).text(), BOOK_NOTE_PX, 1),
        ] {
            let style = self.screen_size.text(px);
            let shaped = self.fonts.wrap(text, style, free as f32, lines);
            let high = height_of(&shaped, sizes::LINE_APART * style.px).ceil() as i32;
            texts.push((text, px, lines, high));
        }
        let words: i32 = texts.iter().map(|t| t.3).sum();
        let height = self.scaled(RESULT_HIGH).max(words + self.scaled(space::L));
        let rule = self.scaled(line::RULE);
        let line = Rect::new(margin, height - rule, width, rule.max(1));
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
            SAVED..=WAITING => {
                let (picture, label) = match state {
                    SAVED => (&icons::DLDONE, "Saved".to_owned()),
                    FETCHING => (
                        &icons::DLRUN,
                        format!("{}%", d.get(Key::ResultProgress(i)).int()),
                    ),
                    _ => (&icons::DLWAIT, "Waiting".to_owned()),
                };
                let glyph = self.scaled(icon::ARROW);
                let at = Rect::new(place.x, place.y, glyph, side);
                nodes.push(Node::new(at, Kind::Icon(Icon(picture), glyph)));
                let gap = self.scaled(icon::GAP);
                let free = wide - glyph - gap;
                let text = Rect::new(at.right() + gap, place.y, free, side);
                nodes.push(Node::new(text, label_text(&label, sizes::BODY, 1)));
            }
            _ => {
                let (label, picture) = if state == FAILED {
                    ("Retry", &icons::RESTART)
                } else {
                    ("Get", &icons::DOWNLOAD)
                };
                let at = (right, 0, height - self.scaled(line::RULE));
                nodes.push(
                    row_button(self.screen_size, self.fonts, label, Some(Icon(picture)), at)
                        .act(fetch),
                );
            }
        }
        self.push(height, nodes);
    }
}
