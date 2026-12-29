//! What lies on top of a page: the quick panel, a dialog and the menu.

use super::parts::ready;
use super::{Build, ScreenId};
use crate::canvas::{BLACK, PALE, Rect};
use crate::data::{Action, Data, Key, Shows, Value};
use crate::quick;
use crate::widgets::{Act, Kind, Node, corner, height_of};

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
        let w = self.screen_width();
        let wide = self.scaled(800).min(w - 2 * self.scaled(20));
        let style = self.screen_size.text(50).bold();
        let lines = self
            .fonts
            .wrap(title, style, (wide - 2 * self.scaled(50)) as f32, 3);
        let title_height = (lines.len() as f32 * 1.35 * style.px).ceil() as i32;
        let each = self.scaled(116);
        let small = self.screen_size.text(40);
        let body_lines = self
            .fonts
            .wrap(body, small, (wide - 2 * self.scaled(60)) as f32, 6);
        let body_height = height_of(&body_lines, 1.35 * small.px).ceil() as i32;
        let height = body_height
            + self.scaled(30 + 10)
            + title_height
            + self.scaled(30)
            + choices.len() as i32 * each
            + self.scaled(30);
        let area = Rect::new(
            (w - wide) / 2,
            self.scaled(440).min((self.screen_size.height - height) / 2),
            wide,
            height,
        );
        let outside = Node::new(Rect::new(0, 0, w, self.screen_size.height), Kind::Hit);
        self.built.fixed.push(outside.act(Act::Back));
        let frame = Kind::Box {
            radius: self.scaled(corner::BOX),
            border: self.scaled(4).max(1),
            ink: BLACK,
        };
        self.built.fixed.push(Node::new(area, frame));
        let head = Rect::new(
            area.x + self.scaled(50),
            area.y + self.scaled(40),
            wide - 2 * self.scaled(50),
            title_height,
        );
        let kind = Kind::Text {
            text: title.into(),
            px: 50,
            bold: true,
            centred: true,
            lines: 3,
        };
        self.built.fixed.push(Node::new(head, kind));
        let mut y = head.bottom();
        if !body.is_empty() {
            let inner = wide - 2 * self.scaled(60);
            let at = Rect::new(
                area.x + self.scaled(60),
                y + self.scaled(10),
                inner,
                body_height,
            );
            let kind = Kind::Text {
                text: body.into(),
                px: 40,
                bold: false,
                centred: true,
                lines: 6,
            };
            self.built.fixed.push(Node::new(at, kind));
            y = at.bottom();
        }
        y += self.scaled(30);
        for &(label, bold, act) in choices {
            let at = Rect::new(area.x + self.scaled(8), y, wide - 2 * self.scaled(8), each);
            let kind = Kind::Plain {
                label: label.into(),
                bold,
                centred: true,
            };
            self.built.fixed.push(Node::new(at, kind).act(act));
            y += each;
        }
    }

    pub(super) fn menu(&mut self) {
        let w = self.screen_width();
        let (wide, each) = (
            self.scaled(640).min(w - 2 * self.scaled(24)),
            self.scaled(112),
        );
        let entries = [
            ("Highlights", Act::Do(Action::Highlights)),
            ("Statistics", Act::Do(Action::Statistics)),
            ("Get books", Act::Open(ScreenId::BookSources)),
            ("Exit Kashkol", Act::Open(ScreenId::Exit)),
        ];
        let area = Rect::new(
            w - self.scaled(24) - wide,
            self.scaled(196),
            wide,
            each * 4 + 2 * self.scaled(4),
        );
        let outside = Node::new(Rect::new(0, 0, w, self.screen_size.height), Kind::Hit);
        self.built.fixed.push(outside.act(Act::Back));
        let frame = Kind::Box {
            radius: self.scaled(corner::BOX),
            border: self.scaled(4).max(1),
            ink: BLACK,
        };
        self.built.fixed.push(Node::new(area, frame));
        let mut y = area.y + self.scaled(4);
        for (i, (label, act)) in entries.into_iter().enumerate() {
            let at = Rect::new(area.x + self.scaled(4), y, wide - 2 * self.scaled(4), each);
            if i > 0 {
                let line = Rect::new(at.x, at.y, at.w, self.scaled(4).max(1));
                self.built.over.push(Node::new(line, Kind::Fill(PALE)));
            }
            let kind = Kind::Plain {
                label: label.into(),
                bold: false,
                centred: false,
            };
            self.built.fixed.push(Node::new(at, kind).act(act));
            y += each;
        }
    }
}

/// What the quick panel shows, from the app's data.
fn panel_of(d: &dyn Data) -> quick::Panel {
    let small = |key| u8::try_from(d.get(key).int().clamp(0, 255)).unwrap_or(0);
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
    let warm = matches!(d.get(Key::Warmth), Value::Int(_)).then(|| quick::Light {
        level: Some(small(Key::Warmth)),
        max: small(Key::WarmthMax),
    });
    let count = d.get(Key::NoticeCount).count().min(quick::NOTICES);
    let notices = (0..count)
        .map(|i| quick::Notice {
            icon: match d.get(Key::NoticeKind(i)).int() {
                1 => quick::NoticeIcon::Battery,
                2 => quick::NoticeIcon::Books,
                3 => quick::NoticeIcon::Downloaded,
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
        light: quick::Light {
            level: Some(small(Key::Light)),
            max: small(Key::LightMax),
        },
        warm,
        ssh: Some(ssh),
        usb: Some(quick::Toggle::Off),
        notices,
    }
}
