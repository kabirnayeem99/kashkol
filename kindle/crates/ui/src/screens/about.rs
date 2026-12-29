//! About the app and its updates, the credits and the licences.

use super::parts::label_text;
use super::{Build, ScreenId, State};
use crate::canvas::{BLACK, PALE, Rect};
use crate::credits;
use crate::data::{Action, Key, Shows, UpdateState, Value};
use crate::icons::{self, Icon};
use crate::rich;
use crate::widgets::{Act, Kind, Node, Row, height_of, row_button};

/// The least height of a row of this page.
const ROW: i32 = 96;

impl Build<'_> {
    fn art(&mut self, side: i32, above: i32, below: i32) {
        let side = self.scaled(side);
        let area = Rect::new((self.wide - side) / 2, self.scaled(above), side, side);
        let mut nodes = vec![Node::new(area, Kind::Art)];
        // The divider with a star under it.
        let y = area.bottom() + self.scaled(36);
        let (rule, gap, star) = (self.scaled(110), self.scaled(20), self.scaled(48));
        let x = self.wide / 2 - star / 2;
        for at in [x - gap - rule, x + star + gap] {
            let line = Rect::new(at, y, rule, self.scaled(4).max(1));
            nodes.push(Node::new(line, Kind::Fill(PALE)));
        }
        let area_star = Rect::new(x, y - star / 2, star, star);
        nodes.push(Node::new(area_star, Kind::Icon(Icon(&icons::STAR8), star)));
        self.push(area_star.bottom() + self.scaled(below), nodes);
    }

    pub(super) fn about(&mut self) {
        self.head("About", true);
        self.art(160, 12, 12);
        let d = self.data;
        let version = format!("version {}", d.get(Key::Version).text());
        let row = |title: &str, value: String| {
            let mut row = Row::new(title);
            row.value = value;
            row
        };
        if self.has(Key::Version) {
            match d.get(Key::UpdateState) {
                Value::Int(state) => {
                    let named = format!("Version {}", d.get(Key::Version).text());
                    self.update_rows(&named, state);
                }
                _ => self.row(row("Kashkol", version), None, ROW),
            }
        }
        let mut developer = row("Developer", credits::DEVELOPER.into());
        developer.sub = credits::DEVELOPER_SITE.into();
        self.row(developer, None, ROW);
        if self.has(Key::StartedWith) {
            let mut started = row("Started with", d.get(Key::StartedWith).text().into());
            started.sub = "Chosen in KUAL".into();
            self.row(started, None, ROW);
        }
        for (title, key, value) in [
            ("Device", Key::Device, d.get(Key::Device).text().to_owned()),
            (
                "Firmware",
                Key::Firmware,
                d.get(Key::Firmware).text().to_owned(),
            ),
            (
                "Serial number",
                Key::SerialNumber,
                d.get(Key::SerialNumber).text().to_owned(),
            ),
            (
                "Wi-Fi address",
                Key::WifiAddress,
                d.get(Key::WifiAddress).text().to_owned(),
            ),
            ("Screen", Key::Screen, d.get(Key::Screen).text().to_owned()),
            (
                "Storage free",
                Key::StorageFree,
                d.get(Key::StorageFree).text().to_owned(),
            ),
            ("Books", Key::Books, d.get(Key::Books).int().to_string()),
            (
                "Battery",
                Key::Battery,
                format!("{}%", d.get(Key::Battery).int()),
            ),
        ] {
            let unknown = match key {
                Key::Battery => d.get(key) == Value::None,
                Key::Firmware | Key::SerialNumber | Key::WifiAddress => value.is_empty(),
                _ => false,
            };
            if self.has(key) && !unknown {
                let mut row = row(title, value);
                if key == Key::Device {
                    row.sub = d.get(Key::ModelNote).text().into();
                }
                self.row(row, None, ROW);
            }
        }
        if d.get(Key::HasTestPage).on() {
            let open = Act::Do(Action::TestPage);
            self.link("Test page", open, 12);
        }
        if d.shows(Shows::Group(ScreenId::Credits)) {
            let open = Act::Open(ScreenId::Credits);
            self.link("Credits and licences", open, 12);
        }
        // The licence asks that the source can be found from the program.
        let words = Kind::Text {
            text: credits::SOURCE.into(),
            px: 28,
            bold: false,
            centred: true,
            lines: 1,
        };
        let area = Rect::new(0, 0, self.wide, self.scaled(48));
        self.push(area.bottom(), vec![Node::new(area, words)]);
    }

    /// The app's row on About and, once a check was asked for, the line under
    /// it. Nothing is checked or fetched without a tap.
    fn update_rows(&mut self, version: &str, state: i64) {
        use UpdateState as State;
        let states = [
            State::Idle,
            State::Checking,
            State::Newest,
            State::Available,
            State::Downloading,
            State::Ready,
            State::Failed,
            State::NoInternet,
            State::LowBattery,
            State::DidNotStart,
        ];
        let state = usize::try_from(state).ok().and_then(|i| states.get(i));
        let state = state.copied().unwrap_or(State::Idle);
        let d = self.data;
        let text = |key| d.get(key).text();
        let check = ("Check for update", Action::CheckUpdate);
        let retry = |action| ("Retry", action);
        let (line, buttons): (String, Vec<(&str, Action)>) = match state {
            State::Idle => (String::new(), vec![]),
            State::Checking => ("Checking for an update…".into(), vec![]),
            State::Newest => ("This is the newest version.".into(), vec![check]),
            State::Available => (
                format!(
                    "Version {} is available · {}",
                    text(Key::UpdateVersion),
                    text(Key::UpdateSize)
                ),
                vec![("Download", Action::DownloadUpdate)],
            ),
            State::Downloading => (
                format!(
                    "Downloading version {} · {}%",
                    text(Key::UpdateVersion),
                    d.get(Key::UpdateProgress).int()
                ),
                vec![("Cancel", Action::CancelUpdate)],
            ),
            State::Ready => (
                "Ready to install".into(),
                vec![
                    ("Restart now", Action::RestartNow),
                    ("Later", Action::UpdateLater),
                ],
            ),
            State::Failed => (
                format!("The download failed: {}.", text(Key::UpdateError)),
                vec![retry(Action::DownloadUpdate)],
            ),
            State::NoInternet => (
                "No internet. Connect to Wi-Fi, then try again.".into(),
                vec![retry(Action::CheckUpdate)],
            ),
            State::LowBattery => (
                format!(
                    "Battery {}%. Charge your Kindle first.",
                    d.get(Key::Battery).int()
                ),
                vec![retry(Action::CheckUpdate)],
            ),
            State::DidNotStart => (
                "The update did not start. The earlier version is back.".into(),
                vec![check],
            ),
        };
        let mut first = Row::new("Kashkol");
        first.sub = version.into();
        first.rule = line.is_empty();
        if state == State::Idle {
            first.reserve = 340;
        }
        self.row(first, None, ROW);
        if state == State::Idle {
            let block = self.built.blocks.last_mut().expect("just pushed");
            let (row, height) = (block.nodes[0].area, block.height);
            let at = (row.right(), 0, height - self.screen_size.s(4));
            let button = row_button(self.screen_size, self.fonts, check.0, None, at);
            block.nodes.push(button.act(Act::Do(check.1)));
            return;
        }
        self.update_line(state, &line, &buttons);
    }

    /// What is known of an update, under the app's row: the words, the buttons
    /// for what can be done and, for a new version, what is new in it.
    fn update_line(&mut self, state: UpdateState, line: &str, buttons: &[(&str, Action)]) {
        use UpdateState as State;
        let d = self.data;
        let text = |key| d.get(key).text();
        let margin = self.scaled(50);
        let width = self.wide - 2 * margin;
        let height = self.scaled(96);
        // The buttons from the right, the words in what they leave.
        let mut nodes = Vec::new();
        let mut right = margin + width;
        for &(label, action) in buttons.iter().rev() {
            let at = (right, 0, height - self.scaled(4));
            let button = row_button(self.screen_size, self.fonts, label, None, at);
            right = button.area.x - self.scaled(20);
            nodes.push(button.act(Act::Do(action)));
        }
        let words = Rect::new(margin, 0, right - margin, height - self.scaled(4));
        nodes.push(Node::new(words, label_text(line, 32, 2)));
        let mut total = height;
        if state == State::Available && !text(Key::UpdateNews).is_empty() {
            let news = format!("What’s new: {}", text(Key::UpdateNews));
            let style = self.screen_size.text(32);
            let lines = self.fonts.wrap(&news, style, width as f32, 3);
            let high = height_of(&lines, 1.35 * style.px).ceil() as i32;
            let kind = Kind::Note {
                text: news,
                centred: false,
            };
            nodes.push(Node::new(Rect::new(margin, height, width, high), kind));
            total += high + self.scaled(12);
        }
        let rule = self.scaled(4).max(1);
        let line = Rect::new(margin, total - rule, width, rule);
        nodes.push(Node::new(line, Kind::Fill(PALE)));
        self.push(total, nodes);
    }

    pub(super) fn credits(&mut self) {
        self.head("Credits and licences", true);
        let top = self.built.body.y;
        self.built.body = Rect::new(0, top, self.screen_width(), self.screen_size.height - top);
        // Rows from 60 to 60 from the edges, narrower beside the scroll bar.
        let x = self.scaled(60);
        let width = self.wide - x - self.scaled(48);
        self.credit(&credits::KOREADER, x, width);
        for (heading, entries) in credits::GROUPS {
            let (above, high) = (self.scaled(20), self.scaled(56));
            let title = Kind::Text {
                text: heading.into(),
                px: 36,
                bold: true,
                centred: false,
                lines: 1,
            };
            let rule = self.scaled(4).max(1);
            let title = Node::new(Rect::new(x, above, width, high), title);
            let line = Rect::new(x, above + high, width, rule);
            let nodes = vec![title, Node::new(line, Kind::Fill(BLACK))];
            self.push(above + high + rule, nodes);
            for entry in entries {
                self.credit(entry, x, width);
            }
        }
        let words = Kind::Text {
            text: "Not connected with Amazon".into(),
            px: 28,
            bold: false,
            centred: true,
            lines: 1,
        };
        let above = self.scaled(24);
        let area = Rect::new(x, above, width, self.scaled(48));
        self.push(area.bottom(), vec![Node::new(area, words)]);
        self.link("Licences", Act::Open(ScreenId::Licences), 0);
    }

    fn credit(&mut self, entry: &credits::Entry, x: i32, width: i32) {
        let address = entry.url.trim_start_matches("https://");
        let address = address.trim_start_matches("www.").trim_end_matches('/');
        let kind = Kind::Credit {
            name: entry.name.into(),
            line: entry.line.into(),
            address: address.into(),
        };
        let high = self.scaled(64);
        let node = Node::new(Rect::new(x, 0, width, high), kind);
        self.push(high, vec![node]);
    }

    /// Every licence text, and what the licences ask to be said.
    pub(super) fn licences(&mut self) {
        self.head("Licences", true);
        let top = self.built.body.y;
        self.built.body = Rect::new(0, top, self.screen_width(), self.screen_size.height - top);
        let x = self.scaled(60);
        let width = self.wide - x - self.scaled(48);
        for (number, entry) in credits::licensed() {
            let mut row = Row::new(entry.name);
            row.value = entry.licence.into();
            row.quiet = true;
            row.chevron = true;
            let height = self.scaled(100);
            let mut node = Node::new(Rect::new(x, 0, width, height), Kind::Row(row));
            node.act = Some(Act::Open(ScreenId::Licence(number)));
            self.push(height, vec![node]);
        }
        let style = self.screen_size.text(28);
        let lines = self.fonts.wrap(credits::CLOSING, style, width as f32, 4);
        let high = height_of(&lines, 1.35 * style.px).ceil() as i32 + self.scaled(8);
        let words = Kind::Text {
            text: credits::CLOSING.into(),
            px: 28,
            bold: false,
            centred: true,
            lines: 4,
        };
        let above = self.scaled(30);
        let node = Node::new(Rect::new(x, above, width, high), words);
        self.push(high + 2 * above, vec![node]);
    }

    pub(super) fn licence(&mut self, i: usize, state: &State) {
        let Some(entry) = credits::get(i) else {
            return;
        };
        self.head(entry.name, true);
        let top = self.built.body.y;
        let view = self.screen_size.height - top;
        self.built.body = Rect::new(0, top, self.screen_width(), view);
        let text = match self.data.get(Key::LicenceText(i)) {
            Value::Text(text) => text,
            _ => "…",
        };
        // The files are wrapped by hand: a blank line ends a paragraph.
        let paragraphs: Vec<_> = text
            .replace('\r', "")
            .split("\n\n")
            .flat_map(|p| rich::plain(&p.replace('\n', " ")))
            .collect();
        let x = self.scaled(60);
        let width = self.wide - x - self.scaled(48);
        let mut counts = state.counts.clone();
        let (blocks, _) = rich::window(
            self.screen_size,
            self.fonts,
            &paragraphs,
            x,
            width,
            &mut counts,
            state.top,
            view,
        );
        self.built.blocks = blocks;
        self.built.counts = counts;
    }
}
