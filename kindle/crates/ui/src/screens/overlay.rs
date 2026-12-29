//! What lies on top of a page: the quick panel, a dialog and the menu.

use super::parts::ready;
use super::{Build, ScreenId};
use crate::canvas::{BLACK, PALE, Rect};
use crate::data::{Action, Data, Key, Shows, Value};
use crate::parts::{self, Arrange, Choice, sign};
use crate::quick;
use crate::size::{line, space};
use crate::widgets::{Act, Kind, Node, corner};

/// The menu of the three dots: its width, each entry's height and its top,
/// under the title bar.
const MENU_WIDE: i32 = 640;
const MENU_ENTRY: i32 = 112;
const MENU_TOP: i32 = 196;
/// The notices as the data numbers them.
const BATTERY_NOTICE: i64 = 1;
const BOOKS_NOTICE: i64 = 2;
const DOWNLOADED_NOTICE: i64 = 3;

impl Build<'_> {
    /// The quick panel, its taps turned into what the pages' controls do.
    pub(super) fn panel(&mut self) {
        let mut panel = panel_of(self.data);
        if !self.data.shows(Shows::Group(ScreenId::Ssh)) {
            panel.ssh = None;
        }
        if !self.data.shows(Shows::Group(ScreenId::Usb)) {
            panel.usb = None;
        }
        let (w, height) = (self.screen_width(), quick::height(self.screen_size, &panel));
        let mut nodes = quick::panel(self.screen_size, self.fonts, &panel);
        for node in &mut nodes {
            let Some(Act::Quick(tap)) = node.act else {
                continue;
            };
            node.act = match tap {
                quick::Tap::Close => Some(Act::Back),
                quick::Tap::Wifi => Some(Act::Toggle(Key::WifiOn)),
                quick::Tap::Night => Some(Act::Toggle(Key::NightMode)),
                quick::Tap::Ssh => Some(Act::Toggle(Key::Ssh)),
                quick::Tap::Usb => Some(Act::Open(ScreenId::Usb)),
                quick::Tap::Sleep => Some(Act::Do(Action::Sleep)),
                quick::Tap::Settings => Some(Act::Open(ScreenId::Settings)),
                quick::Tap::LightStep(by) => Some(Act::Step(Key::Light, by.into())),
                quick::Tap::WarmStep(by) => Some(Act::Step(Key::Warmth, by.into())),
                quick::Tap::ClearNotice(i) => Some(Act::Do(Action::ClearNotice(i))),
                quick::Tap::ClearAll => Some(Act::Do(Action::ClearNotices)),
                // Where on a bar, the finger tells.
                quick::Tap::Light(_) | quick::Tap::Warm(_) | quick::Tap::LightSwitch => {
                    Some(Act::Quick(tap))
                }
                quick::Tap::Inside => None,
            };
        }
        if self.data.get(Key::Battery) == Value::None {
            for node in &mut nodes {
                if let Kind::Status(status) = &mut node.kind {
                    status.battery.clear();
                }
            }
        }
        // A tap on the page below closes the panel.
        if height < self.screen_size.height {
            let below = Rect::new(0, height, w, self.screen_size.height - height);
            nodes.push(Node::new(below, Kind::Hit).act(Act::Back));
        }
        self.built.fixed.extend(nodes);
    }

    /// A box on top of the page: a title and the choices under each other. A
    /// tap outside it goes back.
    pub(super) fn dialog(&mut self, title: &str, body: &str, choices: &[(&str, bool, Act)]) {
        let asked: Vec<Choice> = (choices.iter())
            .map(|&(label, strong, _)| Choice {
                label,
                strong,
                icon: sign(label),
            })
            .collect();
        let screen = self.screen_size;
        let laid = parts::dialog(screen, self.fonts, title, body, &asked, Arrange::Stacked);
        let whole = Rect::new(0, 0, self.screen_width(), screen.height);
        let outside = Node::new(whole, Kind::Hit);
        self.built.fixed.push(outside.act(Act::Back));
        self.built.fixed.extend(laid.frame);
        let acts = choices.iter().map(|c| c.2);
        let chosen = laid.choices.into_iter().zip(acts);
        self.built
            .fixed
            .extend(chosen.map(|(node, act)| node.act(act)));
    }

    pub(super) fn menu(&mut self) {
        let w = self.screen_width();
        let away = self.scaled(space::M);
        let (rule, each) = (self.scaled(line::RULE), self.scaled(MENU_ENTRY));
        let wide = self.scaled(MENU_WIDE).min(w - 2 * away);
        let entries = [
            ("Highlights", Act::Do(Action::Highlights)),
            ("Statistics", Act::Do(Action::Statistics)),
            ("Get books", Act::Open(ScreenId::BookSources)),
            ("Exit Kashkol", Act::Open(ScreenId::Exit)),
        ];
        let area = Rect::new(
            w - away - wide,
            self.scaled(MENU_TOP),
            wide,
            each * entries.len() as i32 + 2 * rule,
        );
        let outside = Node::new(Rect::new(0, 0, w, self.screen_size.height), Kind::Hit);
        self.built.fixed.push(outside.act(Act::Back));
        let frame = Kind::Box {
            radius: self.scaled(corner::BOX),
            border: rule.max(1),
            ink: BLACK,
        };
        self.built.fixed.push(Node::new(area, frame));
        let mut y = area.y + rule;
        for (i, (label, act)) in entries.into_iter().enumerate() {
            let at = Rect::new(area.x + rule, y, wide - 2 * rule, each);
            if i > 0 {
                let line = Rect::new(at.x, at.y, at.w, rule.max(1));
                self.built.over.push(Node::new(line, Kind::Fill(PALE)));
            }
            let kind = Kind::Plain {
                label: label.into(),
                bold: false,
                centred: false,
            };
            let mut entry = Node::new(at, kind).act(act);
            entry.icon = sign(label);
            self.built.fixed.push(entry);
            y += each;
        }
    }
}

/// What the quick panel shows, from the app's data.
fn panel_of(d: &dyn Data) -> quick::Panel {
    let small = |key| u8::try_from(d.get(key).int().clamp(0, u8::MAX.into())).unwrap_or(0);
    let wifi = if d.get(Key::WifiConnecting).on() {
        quick::Wifi::Connecting
    } else if d.get(Key::WifiFailed).on() {
        quick::Wifi::Failed
    } else if d.get(Key::WifiOn).on() {
        quick::Wifi::Connected {
            bars: small(Key::WifiBars),
            no_internet: d.get(Key::WifiNoInternet).on(),
        }
    } else {
        quick::Wifi::Off
    };
    let toggle = |on| {
        if on {
            quick::Toggle::On
        } else {
            quick::Toggle::Off
        }
    };
    let ssh = if d.get(Key::SshBusy).on() {
        quick::Toggle::Busy
    } else if d.get(Key::SshFailed).on() {
        quick::Toggle::Failed
    } else {
        toggle(d.get(Key::Ssh).on())
    };
    // A device without one has no level of it to say.
    let light = |key, max| {
        matches!(d.get(key), Value::Int(_)).then(|| quick::Light {
            level: Some(small(key)),
            max: small(max),
        })
    };
    let count = d.get(Key::NoticeCount).count().min(quick::NOTICES);
    let notices = (0..count)
        .map(|i| quick::Notice {
            icon: match d.get(Key::NoticeKind(i)).int() {
                BATTERY_NOTICE => quick::NoticeIcon::Battery,
                BOOKS_NOTICE => quick::NoticeIcon::Books,
                DOWNLOADED_NOTICE => quick::NoticeIcon::Downloaded,
                _ => quick::NoticeIcon::Info,
            },
            text: ready(d.get(Key::NoticeText(i))).into(),
        })
        .collect();
    quick::Panel {
        time: d.get(Key::Clock).text().into(),
        date: d.get(Key::Date).text().into(),
        battery: small(Key::Battery),
        charging: d.get(Key::Charging).on(),
        wifi,
        night: toggle(d.get(Key::NightMode).on()),
        light: light(Key::Light, Key::LightMax),
        warm: light(Key::Warmth, Key::WarmthMax),
        ssh: Some(ssh),
        usb: Some(quick::Toggle::Off),
        notices,
    }
}
