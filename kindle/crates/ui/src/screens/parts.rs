//! What the pages are made of: the head, rows, words, segments and buttons.

use super::{Block, Build, ScreenId};
use crate::canvas::Rect;
use crate::data::{Data, Key, List, Shows, Value};
use crate::icons::{self, Icon};
use crate::widgets::{Act, Kind, Node, Row, StatusBar, Tail, height_of, row_text};

fn status_bar(data: &dyn Data, date: bool) -> StatusBar {
    let battery = data.get(Key::Battery).int();
    let charging = data.get(Key::Charging).on();
    StatusBar {
        time: data.get(Key::Clock).text().into(),
        date: date.then(|| data.get(Key::Date).text().into()),
        wifi: wifi_icon(data),
        battery: match data.get(Key::Battery) {
            Value::None => String::new(),
            _ => format!("{battery}%"),
        },
        battery_icon: icons::battery(battery, charging),
    }
}

/// The text of a row, or what stands for one that is not ready.
pub(super) fn ready(value: Value<'_>) -> &str {
    match value {
        Value::None => "…",
        value => value.text(),
    }
}

pub(super) fn wifi_icon(data: &dyn Data) -> Icon {
    icons::wifi(
        data.get(Key::WifiOn).on(),
        data.get(Key::WifiConnecting).on(),
        data.get(Key::WifiNoInternet).on(),
        data.get(Key::WifiBars).int(),
    )
}

/// Where the choices of a settings page start, and the room around them.
const CHOICES_LEFT: i32 = 50;
const CHOICES_ABOVE: i32 = 16;
const CHOICES_BELOW: i32 = 24;

impl Build<'_> {
    pub(super) fn scaled(&self, v: i32) -> i32 {
        self.screen_size.s(v)
    }

    /// The screen's width.
    pub(super) fn screen_width(&self) -> i32 {
        self.screen_size.width
    }

    pub(super) fn push(&mut self, height: i32, nodes: Vec<Node>) {
        self.built.blocks.push(Block { height, nodes });
    }

    /// The rows of a long list, after whatever is in the body already. Only
    /// those from the top row to the end of the view are made (and, at the
    /// list's end, those before them that fit too); the others keep a place of
    /// their last known height, or `least`. `make` adds one row.
    pub(super) fn list(
        &mut self,
        list: List,
        count: usize,
        least: i32,
        make: fn(&mut Self, usize),
    ) {
        if count == 0 {
            return;
        }
        let (head, view, least) = (
            self.built.blocks.len(),
            self.built.body.h,
            self.scaled(least),
        );
        let top = self.top.min(head + count - 1);
        let start = top.saturating_sub(head);
        let mut filled: i32 = self.built.blocks.iter().skip(top).map(|b| b.height).sum();
        for i in 0..count {
            let height = match self.known.get(i) {
                Some(&h) if h > 0 => i32::from(h),
                _ => least,
            };
            self.push(height, Vec::new());
        }
        let build = |b: &mut Self, i: usize| {
            make(b, i);
            let block = b.built.blocks.pop().expect("a row");
            let height = block.height;
            b.built.measured.push((i, height.clamp(1, 0xffff) as u16));
            b.built.blocks[head + i] = block;
            height
        };
        let mut end = start;
        while end < count && filled <= view {
            filled += build(self, end);
            end += 1;
        }
        let mut from = start;
        if end == count {
            while from > 0 && filled <= view {
                from -= 1;
                filled += build(self, from);
            }
        }
        self.built.wanted = Some((list, from..end));
    }

    /// The top of a full page: the status line if asked, back arrow and title.
    /// The status line, whose touch opens the panel.
    pub(super) fn head_status(&mut self, area: Rect) {
        let bar = status_bar(self.data, false);
        self.built.fixed.push(Node::new(area, Kind::Status(bar)));
        let reach = Rect::new(0, 0, self.screen_width(), area.h);
        self.built
            .fixed
            .push(Node::new(reach, Kind::Hit).act(Act::Open(ScreenId::Panel)));
    }

    pub(super) fn head(&mut self, title: &str, status: bool) {
        self.head_beside(title, status, 0);
    }

    /// The same, with `room` design pixels left free right of the title.
    pub(super) fn head_beside(&mut self, title: &str, status: bool, room: i32) {
        let mut y = 0;
        if status {
            let area = Rect::new(0, 0, self.screen_width(), self.scaled(80));
            let bar = status_bar(self.data, false);
            self.built.fixed.push(Node::new(area, Kind::Status(bar)));
            // A finger needs more height than the line has: it reaches down
            // beside the back arrow and any button at the right.
            let left = self.scaled(18 + 106);
            let right = self.screen_width() - self.scaled(18 + room);
            let reach = Rect::new(left, 0, right - left, self.scaled(100));
            self.built
                .fixed
                .push(Node::new(reach, Kind::Hit).act(Act::Open(ScreenId::Panel)));
            y = area.h;
        }
        let side = self.scaled(106);
        let back = Rect::new(self.scaled(18), y + self.scaled(3), side, side);
        let icon = Kind::Icon(Icon(&icons::PREVP), self.scaled(64));
        self.built.fixed.push(Node::new(back, icon).act(Act::Back));
        let x = back.right() - self.scaled(9);
        let title = Node::new(
            Rect::new(
                x,
                y,
                self.screen_width() - x - self.scaled(24 + room),
                self.scaled(112),
            ),
            Kind::Text {
                text: title.into(),
                px: 46,
                bold: true,
                centred: false,
                lines: 1,
            },
        );
        self.built.fixed.push(title);
        let top = y + self.scaled(112);
        self.built.body = Rect::new(0, top, self.screen_width(), self.screen_size.height - top);
    }

    /// A list row, at least `min` design pixels high.
    pub(super) fn row(&mut self, row: Row, act: Option<Act>, min: i32) {
        let margin = self.scaled(50);
        let width = self.wide - 2 * margin;
        let text = row_text(self.screen_size, self.fonts, &row, width);
        let inner = (text.title_height + text.sub_height).ceil() as i32 + self.scaled(24);
        let height = inner.max(self.scaled(min));
        let area = Rect::new(margin, 0, width, height);
        let mut node = Node::new(area, Kind::Row(row));
        node.act = act;
        self.push(height, vec![node]);
    }

    pub(super) fn simple(&mut self, title: &str, value: &str, act: Option<Act>) {
        let mut row = Row::new(title);
        row.value = value.into();
        self.row(row, act, 110);
    }

    pub(super) fn open(&mut self, title: &str, value: &str, act: Act) {
        self.open_at(title, value, act, 110);
    }

    /// The same, in a list of rows of another height.
    pub(super) fn open_at(&mut self, title: &str, value: &str, act: Act, min: i32) {
        let mut row = Row::new(title);
        row.value = value.into();
        row.chevron = true;
        self.row(row, Some(act), min);
    }

    /// Whether the app has a use for the row of `key`.
    pub(super) fn has(&self, key: Key) -> bool {
        self.data.shows(Shows::Setting(key))
    }

    pub(super) fn switch(&mut self, title: &str, sub: &str, key: Key, min: i32) {
        if !self.has(key) {
            return;
        }
        let mut row = Row::new(title);
        row.sub = sub.into();
        row.tail = Tail::Switch(self.data.get(key).on());
        self.row(row, Some(Act::Toggle(key)), min);
    }

    /// A row that only names what is under it.
    pub(super) fn heading(&mut self, title: &str) {
        let mut row = Row::new(title);
        row.rule = false;
        self.row(row, None, 80);
    }

    /// Text across the page, with room above and below (design pixels).
    pub(super) fn para(&mut self, text: &str, px: i32, centred: bool, above: i32, below: i32) {
        let margin = if centred { 70 } else { 40 };
        self.para_at(margin, text, px, centred, above, below);
    }

    /// Text that starts where the rows do.
    pub(super) fn aside(&mut self, text: &str, px: i32, above: i32, below: i32) {
        self.para_at(50, text, px, false, above, below);
    }

    fn para_at(&mut self, margin: i32, text: &str, px: i32, centred: bool, above: i32, below: i32) {
        let margin = self.scaled(margin);
        let width = self.wide - 2 * margin;
        let style = self.screen_size.text(px);
        let lines = self.fonts.wrap(text, style, width as f32, 8);
        let each = 1.35 * style.px;
        let height = height_of(&lines, each).ceil() as i32;
        let area = Rect::new(margin, self.scaled(above), width, height);
        let kind = Kind::Text {
            text: text.into(),
            px,
            bold: false,
            centred,
            lines: 8,
        };
        self.push(
            area.bottom() + self.scaled(below),
            vec![Node::new(area, kind)],
        );
    }

    /// A segmented choice. It takes a second row of the page if too wide.
    /// A row of choices under its heading on a settings page.
    pub(super) fn choices(&mut self, labels: &[&str], key: Key) {
        self.segments(
            labels,
            key,
            Some(CHOICES_LEFT),
            CHOICES_ABOVE,
            CHOICES_BELOW,
        );
    }

    pub(super) fn segments(
        &mut self,
        labels: &[&str],
        key: Key,
        x: Option<i32>,
        above: i32,
        below: i32,
    ) {
        let chosen = self.data.get(key).int();
        let style = self.screen_size.text(38);
        let pad = self.scaled(24);
        let mut widths: Vec<i32> = labels
            .iter()
            .map(|l| {
                (self.fonts.single(l, style).width.ceil() as i32 + 2 * pad).max(self.scaled(106))
            })
            .collect();
        let room = self.wide - 2 * self.scaled(24);
        let mut total: i32 = widths.iter().sum();
        if total > room {
            widths = vec![room / labels.len() as i32; labels.len()];
            total = widths.iter().sum();
        }
        let mut left = x.map_or((self.wide - total) / 2, |x| {
            self.scaled(x).min(self.wide - total)
        });
        let (top, height) = (self.scaled(above), self.scaled(106) + 2 * self.scaled(4));
        let nodes = labels
            .iter()
            .zip(widths)
            .enumerate()
            .map(|(i, (label, width))| {
                let kind = Kind::Segment {
                    label: (*label).into(),
                    selected: chosen == i as i64,
                    first: i == 0,
                    last: i + 1 == labels.len(),
                };
                let node = Node::new(Rect::new(left, top, width, height), kind);
                left += width;
                node.act(Act::Choose(key, i))
            })
            .collect();
        self.push(top + height + self.scaled(below), nodes);
    }

    pub(super) fn button(
        &mut self,
        label: &str,
        filled: bool,
        width: Option<i32>,
        act: Act,
        above: i32,
    ) {
        let style = self.screen_size.text(42);
        let width = match width {
            Some(w) => self.scaled(w),
            None => self.fonts.single(label, style).width.ceil() as i32 + 2 * self.scaled(38),
        }
        .min(self.wide - 2 * self.scaled(40));
        let x = if filled {
            (self.wide - width) / 2
        } else {
            self.scaled(40)
        };
        let area = Rect::new(x, self.scaled(above), width, self.scaled(106));
        let kind = Kind::Button {
            label: label.into(),
            filled,
            icon: None,
        };
        self.push(area.bottom(), vec![Node::new(area, kind).act(act)]);
    }

    /// A [`Kind::Link`] in the middle, its area wider than its words.
    pub(super) fn link(&mut self, label: &str, act: Act, above: i32) {
        let words = self.fonts.single(label, self.screen_size.text(32)).width;
        let width = (words.ceil() as i32 + 2 * self.scaled(20))
            .max(self.scaled(90))
            .min(self.wide);
        let area = Rect::new(
            (self.wide - width) / 2,
            self.scaled(above),
            width,
            self.scaled(100),
        );
        let node = Node::new(area, Kind::Link(label.into())).act(act);
        self.push(area.bottom(), vec![node]);
    }

    /// Dark grey words across the page, with room above and below.
    pub(super) fn note(&mut self, text: &str, above: i32, below: i32) {
        let margin = self.scaled(50);
        let width = self.wide - 2 * margin;
        let style = self.screen_size.text(32);
        let lines = self.fonts.wrap(text, style, width as f32, 3);
        let height = height_of(&lines, 1.35 * style.px).ceil() as i32;
        let area = Rect::new(margin, self.scaled(above), width, height);
        let kind = Kind::Note {
            text: text.into(),
            centred: false,
        };
        let node = Node::new(area, kind);
        self.push(area.bottom() + self.scaled(below), vec![node]);
    }
}

pub(super) fn label_text(text: &str, px: i32, lines: usize) -> Kind {
    Kind::Text {
        text: text.into(),
        px,
        bold: false,
        centred: false,
        lines,
    }
}
