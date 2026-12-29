//! The list of settings, and the pages of sleep, time and the USB cable.

use super::parts::wifi_icon;
use super::{Build, SLEEP_SCREENS, ScreenId};
use crate::canvas::Rect;
use crate::data::{Action, Key, Shows};
use crate::icons::{self, Icon};
use crate::size::height;
use crate::widgets::{Act, Kind, Node, Row, Tail};

/// The room above and below a line of explanation.
const NOTE_ROOM: i32 = 24;
/// The USB page: its sign, the room under it, between its words and above its
/// button, the words' size and the button's width.
const SIGN: i32 = 150;
const SIGN_ABOVE: i32 = 60;
const SIGN_BELOW: i32 = 40;
const WORDS: i32 = 40;
const WORDS_APART: i32 = 30;
const BUTTON_ABOVE: i32 = 70;
const BUTTON_WIDE: i32 = 700;
/// The room above the button that sets the time.
const SET_ABOVE: i32 = 40;

impl Build<'_> {
    pub(super) fn settings(&mut self) {
        self.head("Settings", true);
        let on = |b: bool| if b { "On" } else { "Off" };
        let d = self.data;
        let battery = icons::battery(d.get(Key::Battery).int(), false);
        let light = icons::light(d.get(Key::Light).int(), d.get(Key::LightMax).int());
        let folder = d.get(Key::BooksFolder).text();
        let groups: &[(&str, Icon, &str, ScreenId)] = &[
            (
                "Wi-Fi",
                wifi_icon(d),
                on(d.get(Key::WifiOn).on()),
                ScreenId::Wifi,
            ),
            (
                "SSH",
                ssh_icon(d.get(Key::Ssh).on()),
                on(d.get(Key::Ssh).on()),
                ScreenId::Ssh,
            ),
            ("Library", Icon(&icons::BOOKS), folder, ScreenId::Library),
            ("Display", light, "", ScreenId::Display),
            (
                "Reading defaults",
                Icon(&icons::TEXTSIZE),
                "",
                ScreenId::ReadingDefaults,
            ),
            (
                "Dictionaries",
                Icon(&icons::BOOK),
                "",
                ScreenId::Dictionaries,
            ),
            ("Gestures", Icon(&icons::TOUCH), "", ScreenId::Gestures),
            ("Keyboard", Icon(&icons::GLOBE), "", ScreenId::Keyboard),
            ("Sleep and battery", battery, "", ScreenId::Sleep),
            ("Time sync", Icon(&icons::CLOCK), "", ScreenId::TimeSync),
            ("About", Icon(&icons::INFO), "", ScreenId::About),
        ];
        for &(title, icon, value, page) in groups {
            if !d.shows(Shows::Group(page)) {
                continue;
            }
            let mut row = Row::new(title);
            row.icon = Some(icon);
            row.value = value.into();
            row.chevron = true;
            self.row(row, Some(Act::Open(page)), height::ROW);
        }
    }

    pub(super) fn daily_goal(&mut self) {
        self.head("Daily goal", true);
        self.heading("Read each day");
        let kinds = ["Off", "Minutes", "Pages"];
        self.choices(&kinds, Key::DailyGoal);
        let d = self.data;
        let choices: Vec<&str> = (0..d.get(Key::GoalChoices).count())
            .map(|i| d.get(Key::GoalChoice(i)).text())
            .collect();
        if !choices.is_empty() {
            self.heading("How many");
            self.choices(&choices, Key::GoalAmount);
        }
        let where_shown = "Reading statistics show how much of it is done today.";
        self.note(where_shown, NOTE_ROOM, NOTE_ROOM);
    }

    pub(super) fn sleep(&mut self) {
        self.head("Sleep and battery", true);
        let d = self.data;
        let chosen = d
            .get(Key::SleepScreen)
            .int()
            .clamp(0, SLEEP_SCREENS.len() as i64 - 1) as usize;
        if d.get(Key::SystemSleepScreen).on() {
            self.heading("This Kindle shows its own sleep screen, with ads");
        } else if self.has(Key::SleepScreen) {
            let act = Act::Open(ScreenId::SleepPicture);
            self.open("Sleep screen", SLEEP_SCREENS[chosen], act);
        }
        if self.has(Key::SleepAfter) {
            self.heading("Sleep after");
            let labels = ["5 min", "10 min", "15 min", "30 min"];
            self.choices(&labels, Key::SleepAfter);
        }
        if self.has(Key::BatteryShownBelow) {
            self.heading("Show battery when at or below");
            let labels = ["20%", "30%", "40%", "Always"];
            self.choices(&labels, Key::BatteryShownBelow);
        }
        self.switch("Warn me at 15%", "", Key::WarnAtLow, height::ROW);
        self.switch(
            "Sleep when the cover closes",
            "",
            Key::SleepOnCover,
            height::ROW,
        );
    }

    pub(super) fn sleep_picture(&mut self) {
        self.head("Sleep screen", false);
        let d = self.data;
        let chosen = d.get(Key::SleepScreen).int();
        for (i, name) in SLEEP_SCREENS.iter().enumerate() {
            let mut row = Row::new(name);
            row.tail = Tail::Radio(chosen == i as i64);
            self.row(row, Some(Act::Choose(Key::SleepScreen, i)), height::TOUCH);
        }
        let act = Act::Do(Action::ChoosePicture);
        let name = d.get(Key::PictureName);
        self.open("Choose a picture", name.text(), act);
        let folder = d.get(Key::PictureFolder).text();
        let from = format!("From {folder}");
        self.switch(
            "A different picture each time",
            &from,
            Key::PictureMode,
            height::TOUCH,
        );
        self.switch(
            "Show statistics on the picture",
            "",
            Key::StatsOnPicture,
            height::TOUCH,
        );
        self.switch("Show whole picture", "", Key::WholePicture, height::TOUCH);
    }

    pub(super) fn time_sync(&mut self) {
        self.head("Time sync", true);
        let d = self.data;
        self.simple("Time now", d.get(Key::Clock).text(), None);
        self.simple("Date", d.get(Key::Date).text(), None);
        self.switch(
            "Set the clock when Wi-Fi connects",
            "",
            Key::SyncClock,
            height::ROW,
        );
        let zone = Act::Do(Action::ChangeTimeZone);
        self.simple("Time zone", d.get(Key::TimeZone).text(), Some(zone));
        self.button(
            ("Set the time now", Icon(&icons::CLOCK)),
            false,
            None,
            Act::Do(Action::SetTimeNow),
            SET_ABOVE,
        );
    }

    pub(super) fn usb(&mut self) {
        self.head("Connect to computer", true);
        let side = self.scaled(SIGN);
        let area = Rect::new((self.wide - side) / 2, self.scaled(SIGN_ABOVE), side, side);
        let icon = Node::new(area, Kind::Icon(Icon(&icons::USB), side));
        self.push(area.bottom() + self.scaled(SIGN_BELOW), vec![icon]);
        self.para("USB is paused while Kashkol is open.", WORDS, true, 0, 0);
        self.para(
            "Kashkol will first close your book and save your place. Then you can use the USB cable.",
            WORDS,
            true,
            WORDS_APART,
            0,
        );
        let act = Act::Do(Action::AllowUsb);
        let words = ("Close book and allow USB", Icon(&icons::USB));
        self.button(words, true, Some(BUTTON_WIDE), act, BUTTON_ABOVE);
    }
}

fn ssh_icon(on: bool) -> Icon {
    Icon(if on { &icons::SSHON } else { &icons::SSHOFF })
}
