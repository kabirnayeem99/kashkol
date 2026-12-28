//! What lies on top of a page: the quick panel, a dialog and the menu.

use super::parts::ready;
use super::{Build, Page};
use crate::canvas::{BLACK, PALE, Rect};
use crate::data::{Action, Data, Key, Shows, Value};
use crate::quick;
use crate::widgets::{Act, Kind, Node, height_of};

impl Build<'_> {
    /// The quick panel, its taps turned into what the pages' controls do.
    pub(super) fn panel(&mut self) {
        let mut panel = panel_of(self.data);
        if !self.data.shows(Shows::Group(Page::Ssh)) {
            panel.ssh = None;
        }
        if !self.data.shows(Shows::Group(Page::Usb)) {
            panel.usb = None;
        }
        let (w, height) = (self.w(), quick::height(self.look, &panel));
        let mut nodes = quick::panel(self.look, self.fonts, &panel);
        for node in &mut nodes {
            let Some(Act::Quick(tap)) = node.act else {
                continue;
            };
            node.act = match tap {
                quick::Tap::Close => Some(Act::Back),
                quick::Tap::Wifi => Some(Act::Toggle(Key::WifiOn)),
                quick::Tap::Night => Some(Act::Toggle(Key::NightMode)),
                quick::Tap::Ssh => Some(Act::Toggle(Key::Ssh)),
                quick::Tap::Usb => Some(Act::Open(Page::Usb)),
                quick::Tap::Sleep => Some(Act::Do(Action::Sleep)),
                quick::Tap::Settings => Some(Act::Open(Page::Settings)),
                quick::Tap::LightStep(by) => Some(Act::Step(Key::Light, by.into())),
                quick::Tap::WarmStep(by) => Some(Act::Step(Key::Warmth, by.into())),
                quick::Tap::ClearNotice(i) => Some(Act::Do(Action::ClearNotice(i))),
                quick::Tap::ClearAll => Some(Act::Do(Action::ClearNotices)),
                // Where on a bar, the finger tells.
                quick::Tap::Light(_) | quick::Tap::Warm(_) => Some(Act::Quick(tap)),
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
        if height < self.look.height {
            let below = Rect::new(0, height, w, self.look.height - height);
            nodes.push(Node::new(below, Kind::Hit).act(Act::Back));
        }
        self.layout.fixed.extend(nodes);
    }

    /// A box on top of the page: a title and the choices under each other. A
    /// tap outside it goes back.
    pub(super) fn dialog(&mut self, title: &str, body: &str, choices: &[(&str, bool, Act)]) {
        let w = self.w();
        let wide = self.s(800).min(w - 2 * self.s(20));
        let style = self.look.text(50).bold();
        let lines = self
            .fonts
            .wrap(title, style, (wide - 2 * self.s(50)) as f32, 3);
        let title_height = (lines.len() as f32 * 1.35 * style.px).ceil() as i32;
        let each = self.s(116);
        let small = self.look.text(40);
        let body_lines = self
            .fonts
            .wrap(body, small, (wide - 2 * self.s(60)) as f32, 6);
        let body_height = height_of(&body_lines, 1.35 * small.px).ceil() as i32;
        let height = body_height
            + self.s(30 + 10)
            + title_height
            + self.s(30)
            + choices.len() as i32 * each
            + self.s(30);
        let area = Rect::new(
            (w - wide) / 2,
            self.s(440).min((self.look.height - height) / 2),
            wide,
            height,
        );
        let outside = Node::new(Rect::new(0, 0, w, self.look.height), Kind::Hit);
        self.layout.fixed.push(outside.act(Act::Back));
        let frame = Kind::Panel {
            radius: self.s(36),
            border: self.s(4).max(1),
            ink: BLACK,
        };
        self.layout.fixed.push(Node::new(area, frame));
        let head = Rect::new(
            area.x + self.s(50),
            area.y + self.s(40),
            wide - 2 * self.s(50),
            title_height,
        );
        let kind = Kind::Text {
            text: title.into(),
            px: 50,
            bold: true,
            centred: true,
            lines: 3,
        };
        self.layout.fixed.push(Node::new(head, kind));
        let mut y = head.bottom();
        if !body.is_empty() {
            let inner = wide - 2 * self.s(60);
            let at = Rect::new(area.x + self.s(60), y + self.s(10), inner, body_height);
            let kind = Kind::Text {
                text: body.into(),
                px: 40,
                bold: false,
                centred: true,
                lines: 6,
            };
            self.layout.fixed.push(Node::new(at, kind));
            y = at.bottom();
        }
        y += self.s(30);
        for &(label, bold, act) in choices {
            let at = Rect::new(area.x + self.s(8), y, wide - 2 * self.s(8), each);
            let kind = Kind::Plain {
                label: label.into(),
                bold,
                centred: true,
            };
            self.layout.fixed.push(Node::new(at, kind).act(act));
            y += each;
        }
    }

    pub(super) fn menu(&mut self) {
        let w = self.w();
        let (wide, each) = (self.s(640).min(w - 2 * self.s(24)), self.s(112));
        let entries = [
            ("Highlights", Act::Do(Action::Highlights)),
            ("Statistics", Act::Do(Action::Statistics)),
            ("Get books", Act::Open(Page::Catalogues)),
            ("Exit Kashkol", Act::Open(Page::Exit)),
        ];
        let area = Rect::new(
            w - self.s(24) - wide,
            self.s(196),
            wide,
            each * 4 + 2 * self.s(4),
        );
        let outside = Node::new(Rect::new(0, 0, w, self.look.height), Kind::Hit);
        self.layout.fixed.push(outside.act(Act::Back));
        let frame = Kind::Panel {
            radius: self.s(36),
            border: self.s(4).max(1),
            ink: BLACK,
        };
        self.layout.fixed.push(Node::new(area, frame));
        let mut y = area.y + self.s(4);
        for (i, (label, act)) in entries.into_iter().enumerate() {
            let at = Rect::new(area.x + self.s(4), y, wide - 2 * self.s(4), each);
            if i > 0 {
                let line = Rect::new(at.x, at.y, at.w, self.s(4).max(1));
                self.layout.over.push(Node::new(line, Kind::Fill(PALE)));
            }
            let kind = Kind::Plain {
                label: label.into(),
                bold: false,
                centred: false,
            };
            self.layout.fixed.push(Node::new(at, kind).act(act));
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
