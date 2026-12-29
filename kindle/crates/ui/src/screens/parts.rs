//! What the pages are made of: the head, rows, words, segments and buttons.

use super::{Block, Build, ScreenId};
use crate::canvas::Rect;
use crate::data::{Data, Key, List, Shows, Value};
use crate::icons::{self, Icon};
use crate::parts::{TitleButton, title_nodes};
use crate::size::{self, height, icon, line, space, text as sizes};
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

/// The room left and right of a page's rows.
pub(super) const ROW_MARGIN: i32 = 50;
/// A line of rows that only names what is under it.
const HEADING_HIGH: i32 = 80;
/// How far down the touch area of the status line reaches: a finger needs more
/// than the line is high.
const STATUS_REACH: i32 = 100;
/// The room of centred words, of the segments across and of a button's words.
const CENTRED_MARGIN: i32 = 70;
const BUTTON_PAD: i32 = 38;
const BUTTON_TEXT: i32 = 42;
const SEGMENT_TEXT: i32 = 38;
/// The most lines of a paragraph and of a note.
const PARA_LINES: usize = 8;
const NOTE_LINES: usize = 3;
/// A link: the room beside its words, its least width and its height.
const LINK_PAD: i32 = 20;
const LINK_LEAST: i32 = 90;
const LINK_HIGH: i32 = 100;

/// Where the choices of a settings page start, and the room around them.
const CHOICES_LEFT: i32 = ROW_MARGIN;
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
            b.built
                .measured
                .push((i, height.clamp(1, u16::MAX.into()) as u16));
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
            let area = Rect::new(0, 0, self.screen_width(), self.scaled(height::STATUS));
            let bar = status_bar(self.data, false);
            self.built.fixed.push(Node::new(area, Kind::Status(bar)));
            // A finger needs more height than the line has: it reaches down
            // beside the back arrow and any button at the right.
            let left = self.scaled(size::EDGE + height::TOUCH);
            let right = self.screen_width() - self.scaled(size::EDGE + room);
            let reach = Rect::new(left, 0, right - left, self.scaled(STATUS_REACH));
            self.built
                .fixed
                .push(Node::new(reach, Kind::Hit).act(Act::Open(ScreenId::Panel)));
            y = area.h;
        }
        let screen = self.screen_size;
        let (back, words) = title_nodes(screen, y, title, Some(TitleButton::Back), room);
        self.built
            .fixed
            .extend(back.map(|back| back.act(Act::Back)));
        self.built.fixed.push(words);
        let top = y + self.scaled(height::TITLE_BAR);
        self.built.body = Rect::new(0, top, self.screen_width(), self.screen_size.height - top);
    }

    /// A list row, at least `min` design pixels high.
    pub(super) fn row(&mut self, row: Row, act: Option<Act>, min: i32) {
        let margin = self.scaled(ROW_MARGIN);
        let width = self.wide - 2 * margin;
        let text = row_text(self.screen_size, self.fonts, &row, width);
        let inner = (text.title_height + text.sub_height).ceil() as i32 + self.scaled(space::M);
        let height = inner.max(self.scaled(min));
        let area = Rect::new(margin, 0, width, height);
        let mut node = Node::new(area, Kind::Row(row));
        node.act = act;
        self.push(height, vec![node]);
    }

    pub(super) fn simple(&mut self, title: &str, value: &str, act: Option<Act>) {
        let mut row = Row::new(title);
        row.value = value.into();
        self.row(row, act, height::ROW);
    }

    pub(super) fn open(&mut self, title: &str, value: &str, act: Act) {
        self.open_at(title, value, act, height::ROW);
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
        self.row(row, None, HEADING_HIGH);
    }

    /// Text across the page, with room above and below (design pixels).
    pub(super) fn para(&mut self, text: &str, px: i32, centred: bool, above: i32, below: i32) {
        let margin = if centred { CENTRED_MARGIN } else { space::XL };
        self.para_at(margin, text, px, centred, above, below);
    }

    /// Text that starts where the rows do.
    pub(super) fn aside(&mut self, text: &str, px: i32, above: i32, below: i32) {
        self.para_at(ROW_MARGIN, text, px, false, above, below);
    }

    fn para_at(&mut self, margin: i32, text: &str, px: i32, centred: bool, above: i32, below: i32) {
        let margin = self.scaled(margin);
        let width = self.wide - 2 * margin;
        let style = self.screen_size.text(px);
        let lines = self.fonts.wrap(text, style, width as f32, PARA_LINES);
        let each = sizes::LINE_APART * style.px;
        let height = height_of(&lines, each).ceil() as i32;
        let area = Rect::new(margin, self.scaled(above), width, height);
        let kind = Kind::Text {
            text: text.into(),
            px,
            bold: false,
            centred,
            lines: PARA_LINES,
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
        let style = self.screen_size.text(SEGMENT_TEXT);
        let pad = self.scaled(space::M);
        let mut widths: Vec<i32> = labels
            .iter()
            .map(|l| {
                (self.fonts.single(l, style).width.ceil() as i32 + 2 * pad)
                    .max(self.scaled(height::TOUCH))
            })
            .collect();
        let room = self.wide - 2 * self.scaled(space::M);
        let mut total: i32 = widths.iter().sum();
        if total > room {
            widths = vec![room / labels.len() as i32; labels.len()];
            total = widths.iter().sum();
        }
        let mut left = x.map_or((self.wide - total) / 2, |x| {
            self.scaled(x).min(self.wide - total)
        });
        let edge = self.scaled(line::RULE);
        let (top, height) = (self.scaled(above), self.scaled(height::TOUCH) + 2 * edge);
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

    /// A button with `picture` before its words.
    pub(super) fn button(
        &mut self,
        (label, picture): (&str, Icon),
        filled: bool,
        width: Option<i32>,
        act: Act,
        above: i32,
    ) {
        let style = self.screen_size.text(BUTTON_TEXT);
        let width = match width {
            Some(w) => self.scaled(w),
            None => {
                let beside = icon::beside(sizes::BODY) + icon::GAP;
                let words = self.fonts.single(label, style).width.ceil() as i32;
                words + self.scaled(beside) + 2 * self.scaled(BUTTON_PAD)
            }
        }
        .min(self.wide - 2 * self.scaled(space::XL));
        let x = if filled {
            (self.wide - width) / 2
        } else {
            self.scaled(space::XL)
        };
        let area = Rect::new(x, self.scaled(above), width, self.scaled(height::TOUCH));
        let kind = Kind::Button {
            label: label.into(),
            filled,
            icon: None,
        };
        let mut node = Node::new(area, kind).act(act);
        node.icon = Some(picture);
        self.push(area.bottom(), vec![node]);
    }

    /// A [`Kind::Link`] in the middle, its area wider than its words.
    pub(super) fn link(&mut self, label: &str, act: Act, above: i32) {
        let style = self.screen_size.text(sizes::NOTE);
        let words = self.fonts.single(label, style).width;
        let width = (words.ceil() as i32 + 2 * self.scaled(LINK_PAD))
            .max(self.scaled(LINK_LEAST))
            .min(self.wide);
        let area = Rect::new(
            (self.wide - width) / 2,
            self.scaled(above),
            width,
            self.scaled(LINK_HIGH),
        );
        let node = Node::new(area, Kind::Link(label.into())).act(act);
        self.push(area.bottom(), vec![node]);
    }

    /// Dark grey words across the page, with room above and below.
    pub(super) fn note(&mut self, text: &str, above: i32, below: i32) {
        let margin = self.scaled(ROW_MARGIN);
        let width = self.wide - 2 * margin;
        let style = self.screen_size.text(sizes::NOTE);
        let lines = self.fonts.wrap(text, style, width as f32, NOTE_LINES);
        let height = height_of(&lines, sizes::LINE_APART * style.px).ceil() as i32;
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
