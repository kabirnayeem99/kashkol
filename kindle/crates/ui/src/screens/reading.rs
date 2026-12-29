//! The pages of the display and of reading: fonts, the status line,
//! dictionaries and gestures.

use super::parts::label_text;
use super::{Build, GESTURES, ScreenId};
use crate::canvas::Rect;
use crate::data::{Action, Data, Key, Language, Shows, Value};
use crate::widgets::{Act, Kind, Node, ReadingLine, Row, Tail};

/// The rows of the reading defaults that lead to a font list, each the list's
/// heading too.
/// A row with a switch, and the words said where a list is empty.
const SWITCH_ROW: i32 = 110;
const NOTE_PX: i32 = 34;
const NOTE_ROOM: i32 = 20;

const FONT_ROWS: [(&str, Language); 3] = [
    ("English font", Language::English),
    ("Bangla font", Language::Bangla),
    ("Urdu font", Language::Urdu),
];

/// What the reading status line shows, after the user's switches.
pub fn reading_line(data: &dyn Data) -> ReadingLine {
    let shown = |key: Key| data.get(key).on();
    let battery = data.get(Key::Battery).int();
    let limit = [20, 30, 40, 100][(data.get(Key::BatteryShownBelow).int().clamp(0, 3)) as usize];
    let percent = data.get(Key::ReadPercent).int();
    ReadingLine {
        clock: shown(Key::ShowClock).then(|| data.get(Key::Clock).text().into()),
        percent: shown(Key::ShowRead).then_some(percent),
        chapter: shown(Key::ShowChapterLeft).then(|| data.get(Key::ChapterLeft).text().into()),
        book: shown(Key::ShowBookLeft).then(|| data.get(Key::BookLeft).text().into()),
        battery: (shown(Key::ShowLowBattery)
            && data.get(Key::Battery) != Value::None
            && battery <= limit)
            .then_some(battery),
        bar: shown(Key::ShowProgressBar).then_some(percent),
        inset: 70,
    }
}

/// The least height of a row of the reading defaults.
const ROW: i32 = 100;

impl Build<'_> {
    pub(super) fn display(&mut self) {
        self.head("Display", true);
        if self.has(Key::ScreenRefresh) {
            let mut row = Row::new("Screen refresh");
            row.sub = "Faster may leave faint marks".into();
            row.rule = false;
            self.row(row, None, 140);
            let labels = ["Clean", "Faster"];
            self.segments(&labels, Key::ScreenRefresh, Some(50), 16, 30);
        }
        if self.has(Key::RefreshEvery) {
            let mut row = Row::new("Full page refresh");
            row.sub = "Clears faint marks on the screen".into();
            row.rule = false;
            self.row(row, None, 110);
            let labels = ["Every page", "Every 12", "Chapter only"];
            self.segments(&labels, Key::RefreshEvery, Some(50), 16, 30);
        }
        self.switch(
            "Also refresh at a new chapter",
            "",
            Key::RefreshAtChapter,
            110,
        );
        self.switch(
            "Also refresh pages with pictures",
            "",
            Key::RefreshPictures,
            110,
        );
        self.switch(
            "Swipe on left edge changes light",
            "",
            Key::EdgeSwipeLight,
            110,
        );
        self.switch("24-hour clock", "", Key::Clock24Hours, SWITCH_ROW);
    }

    pub(super) fn reading_defaults(&mut self) {
        self.head("Reading defaults", true);
        let d = self.data;
        for (title, key, language) in [
            ("English books", Key::EnglishAppearance, Language::English),
            ("বাংলা books", Key::BanglaAppearance, Language::Bangla),
            ("\u{200e}اردو books", Key::UrduAppearance, Language::Urdu),
        ] {
            if !self.has(key) {
                continue;
            }
            let act = Act::Do(Action::ReadingFont(language));
            self.open_at(title, d.get(key).text(), act, 100);
        }
        let sub = "Fonts the publisher put in the book";
        self.switch("Use fonts from books", sub, Key::BookFonts, 100);
        if self.has(Key::BookFonts) && d.get(Key::BookFonts).on() {
            self.note("The fonts below are used for books that bring none.", 8, 0);
        }
        for (title, language) in FONT_ROWS {
            if self.has(Key::Font(language)) {
                let value = d.get(Key::Font(language)).text();
                let open = Act::Open(ScreenId::FontList(language));
                self.open_at(title, value, open, 100);
            }
        }
        self.switch("Show close button", "", Key::CloseButton, 100);
        if d.shows(Shows::Group(ScreenId::StatusLine)) {
            let open = Act::Open(ScreenId::StatusLine);
            self.open_at("Status line", "", open, ROW);
        }
        if d.shows(Shows::Group(ScreenId::DailyGoal)) {
            let goal = ["Off", "Minutes", "Pages"];
            let chosen = d.get(Key::DailyGoal).int().max(0) as usize;
            let value = goal.get(chosen).copied().unwrap_or_default();
            self.open_at("Daily goal", value, Act::Open(ScreenId::DailyGoal), ROW);
        }
        if d.shows(Shows::Action(Action::ChangeHighlightStyle)) {
            let act = Act::Do(Action::ChangeHighlightStyle);
            let mut row = Row::new("Highlight style");
            row.value = d.get(Key::HighlightStyle).text().into();
            self.row(row, Some(act), 100);
        }
        let without = "Off: marked text is highlighted at once";
        self.switch("Highlight menu", without, Key::HighlightMenu, ROW);
        self.switch("Hyphenation", "English books", Key::Hyphenation, 100);
        if self.has(Key::Boldness) {
            self.heading("Bold");
            self.segments(&["1", "2", "3", "4", "5"], Key::Boldness, Some(50), 0, 20);
        }
        if self.has(Key::Alignment) {
            self.heading("Alignment");
            let labels = ["Justified", "Left"];
            self.segments(&labels, Key::Alignment, Some(50), 0, 20);
        }
    }

    pub(super) fn font_list(&mut self, language: Language) {
        let title = FONT_ROWS.iter().find(|row| row.1 == language);
        self.head(title.map_or("Font", |row| row.0), true);
        let d = self.data;
        let chosen = d.get(Key::FontChosen(language)).int();
        for i in 0..d.get(Key::FontCount(language)).count() {
            let (margin, height) = (self.scaled(50), self.scaled(190));
            let width = self.wide - 2 * margin;
            let mut row = Row::new("");
            row.tail = Tail::Radio(chosen == i as i64);
            let area = Rect::new(margin, 0, width, height);
            let act = Act::Choose(Key::FontChosen(language), i);
            // The radio button keeps to the right of the words.
            let free = width - self.scaled(100);
            let name = d.get(Key::FontName(language, i)).text();
            let name_at = Rect::new(margin, self.scaled(10), free, self.scaled(90));
            let sample = Rect::new(margin, self.scaled(104), free, self.scaled(76));
            let nodes = vec![
                Node::new(area, Kind::Row(row)).act(act),
                Node::new(name_at, label_text(name, 40, 1)),
                Node::new(sample, Kind::Sample(language, i)),
            ];
            self.push(height, nodes);
        }
        let later =
            "Your own fonts will go in the fonts folder, /mnt/us/fonts, in a later version.";
        self.note(later, 24, 24);
    }

    pub(super) fn status_line(&mut self) {
        self.head("Status line", false);
        for (title, key) in [
            ("Clock", Key::ShowClock),
            ("Read so far", Key::ShowRead),
            ("Left in chapter", Key::ShowChapterLeft),
            ("Left in book", Key::ShowBookLeft),
            ("Progress bar", Key::ShowProgressBar),
            ("Battery when 40% or less", Key::ShowLowBattery),
        ] {
            self.switch(title, "", key, SWITCH_ROW);
        }
        let notes = "In the percentage and the time left";
        self.switch(
            "Leave out notes at the end",
            notes,
            Key::LeaveOutNotes,
            SWITCH_ROW,
        );
        let area = Rect::new(0, self.scaled(80), self.wide, self.scaled(110));
        let line = Kind::ReadingLine(reading_line(self.data));
        self.push(area.bottom(), vec![Node::new(area, line)]);
    }

    pub(super) fn dictionaries(&mut self) {
        self.head("Dictionaries", true);
        self.para(
            "The first one that is on is shown first. A Bengali or Urdu book puts its own dictionary on top.",
            34,
            false,
            20,
            20,
        );
        let d = self.data;
        let found = d.get(Key::DictionaryCount);
        let none = match found {
            Value::None => Some("Looking for dictionaries…"),
            _ if found.count() == 0 => Some("No dictionaries found on this Kindle."),
            _ => None,
        };
        if let Some(words) = none {
            self.para(words, NOTE_PX, true, NOTE_ROOM, NOTE_ROOM);
        }
        for i in 0..found.count() {
            let name = d.get(Key::DictionaryName(i)).text();
            let note = d.get(Key::DictionaryNote(i)).text();
            self.switch(name, note, Key::DictionaryOn(i), SWITCH_ROW);
        }
        let title = "Try the base form of a word";
        self.switch(
            title,
            "If the tapped word is not found",
            Key::BaseForm,
            SWITCH_ROW,
        );
        self.switch(
            "Wikipedia",
            "Searched only when you tap",
            Key::Wikipedia,
            SWITCH_ROW,
        );
    }

    pub(super) fn gestures(&mut self) {
        self.head("Gestures", true);
        for (i, (title, what)) in GESTURES.iter().enumerate() {
            if !self.data.shows(Shows::Gesture(i)) {
                continue;
            }
            if i == 0 {
                let mut row = Row::new(title);
                row.sub = (*what).into();
                self.row(row, None, 120);
            } else {
                self.switch(title, what, Key::Gesture(i), 120);
            }
        }
    }
}
