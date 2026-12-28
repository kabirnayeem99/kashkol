//! The pieces screens are made of. A screen is a list of [`Node`]s: each has a
//! place, a look and perhaps something to do when tapped. Nodes are compared
//! between two pictures of a screen, and only those that changed are drawn.

use std::ops::Range;

use crate::canvas::{BLACK, Canvas, DARK, MID, PALE, Rect, WHITE};
use crate::data::{Data, Key, Language, Picture};
use crate::icons::{self, Icon, Painter};
use crate::keyboard::Press;
use crate::reading::Figure;
use crate::rich::BOLD;
use crate::screens::Page;
use crate::text::{Fonts, Line, Style};

/// The screen's size and density. Figures are written for 300 ppi.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    pub width: i32,
    pub height: i32,
    pub dpi: i32,
}

impl Look {
    pub const PW4: Look = Look {
        width: 1072,
        height: 1448,
        dpi: 300,
    };

    pub const fn new(width: i32, height: i32, dpi: i32) -> Self {
        Look { width, height, dpi }
    }

    /// A length of the design, at this density.
    pub fn s(&self, v: i32) -> i32 {
        (v * self.dpi + 150) / 300
    }

    /// Text of the design's size.
    pub fn text(&self, px: i32) -> Style {
        Style::new(px as f32 * self.dpi as f32 / 300.0)
    }
}

/// What a tap does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// Go on to another page or open something on top of this one.
    Open(Page),
    /// One step back; also closes a dialog, menu or panel.
    Back,
    Toggle(Key),
    Choose(Key, usize),
    Step(Key, i64),
    Do(crate::data::Action),
    Key(Press),
    /// Move a list so that row `to` is first.
    Scroll {
        to: usize,
    },
    /// Do it and close the dialog or page.
    Finish(crate::data::Action),
    Set(Key, bool),
    /// Put the cursor where the tap is.
    Cursor,
    Language(crate::keyboard::Layout),
    /// On the reading toolbar, which the app handles.
    Reading(crate::reading::Tap),
    /// On the quick panel.
    Quick(crate::quick::Tap),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tail {
    None,
    Switch(bool),
    Radio(bool),
    /// A closed lock.
    Lock,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub title: String,
    pub sub: String,
    pub value: String,
    pub icon: Option<Icon>,
    pub tail: Tail,
    pub chevron: bool,
    pub bold: bool,
    /// The pale line under it.
    pub rule: bool,
    /// The line under the title and the value are dark grey.
    pub quiet: bool,
    /// Greyed: it cannot be tapped now.
    pub off: bool,
    /// Design pixels kept free at the right for a control of its own.
    pub reserve: i32,
    /// The title is cut to one line.
    pub one_line: bool,
    /// Read from the right: the words end at the right edge and the value
    /// is at the left. For rows without icon, switch, radio or chevron.
    pub rtl: bool,
}

impl Row {
    pub fn new(title: &str) -> Self {
        Row {
            title: title.into(),
            sub: String::new(),
            value: String::new(),
            icon: None,
            tail: Tail::None,
            chevron: false,
            bold: false,
            rule: true,
            off: false,
            quiet: false,
            reserve: 0,
            one_line: false,
            rtl: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusBar {
    pub time: String,
    /// Set in the panel, which shows no handle.
    pub date: Option<String>,
    pub wifi: Icon,
    pub battery: String,
    pub battery_icon: Icon,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadingLine {
    pub clock: Option<String>,
    pub percent: Option<i64>,
    pub chapter: Option<String>,
    pub book: Option<String>,
    pub battery: Option<i64>,
    /// Per cent read, for the bar.
    pub bar: Option<i64>,
    /// How far the words stand in from both ends, as the text above does.
    pub inset: i32,
}

/// The cursor of a [`Kind::Field`] that shows none.
pub const NO_CURSOR: i32 = i32::MIN;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Words found in a book, `strong` bytes of it in bold, with where they
    /// stand under them. See [`excerpt_row`] for the height it needs.
    Excerpt {
        text: String,
        strong: Range<usize>,
        place: String,
    },
    /// A plain area of one grey.
    Fill(u8),
    /// A rounded box: white inside, with a border.
    Panel {
        radius: i32,
        border: i32,
        ink: u8,
    },
    Text {
        text: String,
        px: i32,
        bold: bool,
        centred: bool,
        lines: usize,
    },
    /// An icon centred in the node.
    Icon(Icon, i32),
    Status(StatusBar),
    Row(Row),
    Segment {
        label: String,
        selected: bool,
        first: bool,
        last: bool,
    },
    Button {
        label: String,
        filled: bool,
        icon: Option<Icon>,
    },
    /// A button with a bold label `px` high: the main action of a screen, or
    /// a small one in a header.
    Strong {
        label: String,
        filled: bool,
        px: i32,
    },
    /// A round button of the quick panel with its name under it.
    Quick {
        icon: Icon,
        label: &'static str,
        /// Filled black, its name bold.
        on: bool,
        /// Its state is not known.
        faint: bool,
    },
    /// Small underlined words that open a page, in the middle of an area a
    /// finger can hit.
    Link(String),
    /// A small button in a row of a list. The node's area is what a finger can
    /// hit, the whole height of the row; the button, `width` pixels wide and
    /// low, is in its middle. Made by [`row_button`].
    RowButton {
        label: String,
        icon: Option<Icon>,
        width: i32,
    },
    /// A choice in a dialog or an entry of a menu.
    Plain {
        label: String,
        bold: bool,
        centred: bool,
    },
    Handle {
        up: bool,
    },
    /// The thumb of a scroll bar: where it starts and ends in the node.
    ScrollBar {
        thumb: (i32, i32),
    },
    /// The triangle above or below a scroll bar; outlined if there is no more.
    Arrow {
        up: bool,
        on: bool,
    },
    /// The text of a field, the cursor in it, and where else it may go.
    Field {
        text: String,
        /// From the node's left to the text's left end.
        start: i32,
        cursor: i32,
        stops: Vec<(i32, usize)>,
    },
    Key {
        label: String,
        /// In place of the label.
        icon: Option<Icon>,
        small: bool,
        dark: bool,
    },
    Cover(usize),
    /// The drawing of the bowl of books.
    Art,
    ReadingLine(ReadingLine),
    /// Draws nothing: only takes taps.
    Hit,
    /// The tab above the keyboard that puts it away.
    Tab,
    /// An icon in one grey.
    Tinted(Icon, i32, u8),
    /// The reading position: a bar with a gap at each chapter's start and an
    /// upright block at the place, 0 to 1000.
    Position {
        at: Option<u16>,
        chapters: std::rc::Rc<[u16]>,
        rtl: bool,
    },
    /// One line of a formatted text; right-to-left lines hug the right edge.
    Rich {
        flat: std::rc::Rc<crate::rich::Flat>,
        range: std::ops::Range<usize>,
        px: i32,
        bold: bool,
        rtl: bool,
    },
    /// A pill with a word in it.
    Chip(String),
    /// The category that is chosen: a filled chip.
    Chosen(String),
    /// How far a book is, over its cover.
    Mark(crate::marks::Mark),
    /// The sheets of a folder; its name or covers are nodes of their own.
    Stack,
    /// One line of the credits: a name in bold, what it is for and, where
    /// there is room, its address at the right.
    Credit {
        name: String,
        line: String,
        address: String,
    },
    /// Small dark grey words that explain the rows by them.
    Note {
        text: String,
        centred: bool,
    },
    /// A font's sample line.
    Sample(Language, usize),
    /// Five stars, filled by halves.
    Stars(u8),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub area: Rect,
    pub kind: Kind,
    pub act: Option<Act>,
}

impl Node {
    pub fn new(area: Rect, kind: Kind) -> Self {
        Node {
            area,
            kind,
            act: None,
        }
    }

    pub fn act(mut self, act: Act) -> Self {
        self.act = Some(act);
        self
    }
}

mod drawing {
    include!(concat!(env!("OUT_DIR"), "/drawing.rs"));
    pub static DRAWING: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/drawing.grey"));
}

/// Everything needed to measure and draw nodes.
pub struct Painting<'a> {
    pub look: Look,
    pub fonts: &'a mut Fonts,
    pub icons: &'a mut Painter,
}

/// How a row's parts share its width.
pub struct RowText {
    pub title: Vec<Line>,
    pub sub: Vec<Line>,
    pub value: Option<Line>,
    pub text_x: i32,
    pub title_height: f32,
    pub sub_height: f32,
}

/// A line's share of a block whose lines are `each` apart. Nastaliq says itself
/// that it needs more.
pub fn line_height(line: &Line, each: f32) -> f32 {
    if line.ascent * 1.4 > line.height + 0.5 {
        line.height.max(each)
    } else {
        each
    }
}

pub fn height_of(lines: &[Line], each: f32) -> f32 {
    lines.iter().map(|l| line_height(l, each)).sum()
}

/// The room over a found result's words and under its place, and between the two.
const ABOVE: i32 = 14;
const BETWEEN: i32 = 10;

/// The height a row needs for two lines of words in the script of `sample`, and
/// the place under them.
pub fn excerpt_row(look: Look, fonts: &mut Fonts, sample: &str, width: i32) -> i32 {
    let style = look.text(36);
    let lines = fonts.wrap(sample, style, width as f32, 1);
    let each = 1.35 * style.px;
    let line = lines.first().map_or(each, |l| line_height(l, each));
    let place = 1.35 * look.text(32).px;
    (2.0 * line + place).ceil() as i32 + look.s(2 * ABOVE + BETWEEN)
}

/// Lays out a row's texts for a row `width` wide.
pub fn row_text(look: Look, fonts: &mut Fonts, row: &Row, width: i32) -> RowText {
    let text_x = if row.icon.is_some() {
        look.s(64 + 28)
    } else {
        0
    };
    let mut free = width - text_x;
    free -= look.s(row.reserve);
    if row.chevron {
        free -= look.s(40 + 28);
    }
    free -= match row.tail {
        Tail::None => 0,
        Tail::Switch(_) => look.s(128 + 28),
        Tail::Radio(_) => look.s(52 + 28),
        Tail::Lock => look.s(44 + 28),
    };
    let value = if row.value.is_empty() {
        None
    } else {
        let px = if row.quiet { 32 } else { 38 };
        let mut lines = fonts.wrap(&row.value, look.text(px), free as f32 * 0.6, 1);
        lines.pop()
    };
    if let Some(line) = &value {
        free -= line.width.ceil() as i32 + look.s(28);
    }
    let mut title_style = look.text(40);
    if row.bold {
        title_style = title_style.bold();
    }
    let most = if row.one_line { 1 } else { 2 };
    let title = fonts.wrap(&row.title, title_style, free.max(1) as f32, most);
    let sub = fonts.wrap(&row.sub, look.text(32), free.max(1) as f32, 2);
    let title_height = height_of(&title, 1.35 * title_style.px);
    let sub_height = height_of(&sub, 1.3 * look.text(32).px);
    RowText {
        title,
        sub,
        value,
        text_x,
        title_height,
        sub_height,
    }
}

impl Painting<'_> {
    fn s(&self, v: i32) -> i32 {
        self.look.s(v)
    }

    /// One line, at most `width` wide, its middle at height `y`.
    fn line(&mut self, canvas: &mut Canvas, text: &str, style: Style, x: i32, y: i32, width: i32) {
        if let Some(line) = self.fonts.wrap(text, style, width.max(1) as f32, 1).pop() {
            let base = Fonts::middle(&line, y as f32, style);
            self.fonts.draw(canvas, &line, x as f32, base, style);
        }
    }

    fn width_of(&mut self, text: &str, style: Style) -> i32 {
        self.fonts.single(text, style).width.ceil() as i32
    }

    /// Lines centred both ways in `area`, or starting at its left.
    fn block(
        &mut self,
        canvas: &mut Canvas,
        lines: &[Line],
        style: Style,
        area: Rect,
        each: f32,
        centred: bool,
    ) {
        let mut top = area.y as f32 + (area.h as f32 - height_of(lines, each)) / 2.0;
        for line in lines {
            let height = line_height(line, each);
            let x = if centred {
                area.x as f32 + (area.w as f32 - line.width) / 2.0
            } else {
                area.x as f32
            };
            let base = Fonts::middle(line, top + height / 2.0, style);
            self.fonts.draw(canvas, line, x, base, style);
            top += height;
        }
    }

    fn icon(&mut self, canvas: &mut Canvas, icon: Icon, side: i32, x: i32, middle: i32) {
        self.icons.draw(canvas, icon, x, middle - side / 2, side);
    }

    pub fn node(&mut self, canvas: &mut Canvas, node: &Node, data: &dyn Data) {
        let a = node.area;
        let (cx, cy) = (a.x + a.w / 2, a.y + a.h / 2);
        let border = self.s(4).max(1);
        match &node.kind {
            Kind::Hit => {}
            Kind::Fill(grey) => canvas.fill(a, *grey),
            Kind::Panel {
                radius,
                border,
                ink,
            } => {
                canvas.round(a, *radius, WHITE);
                canvas.round_frame(a, *radius, *border, *ink);
            }
            Kind::Text {
                text,
                px,
                bold,
                centred,
                lines,
            } => {
                let mut style = self.look.text(*px);
                if *bold {
                    style = style.bold();
                }
                let shaped = self.fonts.wrap(text, style, a.w as f32, *lines);
                self.block(canvas, &shaped, style, a, 1.35 * style.px, *centred);
            }
            Kind::Icon(icon, side) => {
                self.icon(canvas, *icon, *side, cx - side / 2, cy);
            }
            Kind::Status(status) => self.status(canvas, a, status),
            Kind::Row(row) => self.row(canvas, a, row),
            Kind::Segment {
                label,
                selected,
                first,
                last,
            } => {
                // One rounded box shared by the segments: each draws the part of
                // it that falls inside its own area.
                let before = canvas.clip();
                canvas.set_clip(before.intersect(a));
                let radius = self.s(24);
                let mut whole = a;
                if !first {
                    whole.x -= 2 * radius;
                    whole.w += 2 * radius;
                }
                if !last {
                    whole.w += 2 * radius;
                }
                canvas.round(whole, radius, if *selected { BLACK } else { WHITE });
                canvas.round_frame(whole, radius, border, BLACK);
                if !first {
                    canvas.fill(Rect::new(a.x, a.y, self.s(3).max(1), a.h), BLACK);
                }
                let style = self
                    .look
                    .text(38)
                    .ink(if *selected { WHITE } else { BLACK });
                let width = self.width_of(label, style).min(a.w - 2 * border);
                self.line(canvas, label, style, cx - width / 2, cy, width + 1);
                canvas.set_clip(before);
            }
            Kind::Button {
                label,
                filled,
                icon,
            } => {
                let radius = self.s(24);
                canvas.round(a, radius, if *filled { BLACK } else { WHITE });
                canvas.round_frame(a, radius, border, BLACK);
                let style = self.look.text(42).ink(if *filled { WHITE } else { BLACK });
                let side = if icon.is_some() { self.s(48) } else { 0 };
                let gap = if icon.is_some() { self.s(10) } else { 0 };
                let width = self
                    .width_of(label, style)
                    .min(a.w - 2 * border - side - gap);
                let x = cx - (width + side + gap) / 2;
                if let Some(icon) = icon {
                    self.icon(canvas, *icon, side, x, cy);
                }
                self.line(canvas, label, style, x + side + gap, cy, width + 1);
            }
            Kind::Strong { label, filled, px } => {
                let radius = self.s(24);
                canvas.round(a, radius, if *filled { BLACK } else { WHITE });
                canvas.round_frame(a, radius, border, BLACK);
                let style = self.look.text(*px).bold();
                let style = style.ink(if *filled { WHITE } else { BLACK });
                let width = self.width_of(label, style).min(a.w - 2 * border);
                self.line(canvas, label, style, cx - width / 2, cy, width + 1);
            }
            Kind::Link(label) => {
                let style = self.look.text(32);
                let width = self.width_of(label, style).min(a.w);
                let x = cx - width / 2;
                let line = self.fonts.single(label, style);
                let base = Fonts::middle(&line, cy as f32, style);
                self.fonts.draw(canvas, &line, x as f32, base, style);
                // Solid and on whole pixels, just under the words.
                let under = base.round() as i32 + self.s(7);
                canvas.fill(Rect::new(x, under, width, self.s(2).max(1)), BLACK);
            }
            Kind::RowButton { label, icon, width } => {
                let shape = row_button_box(self.look, a, *width);
                let radius = self.s(12);
                canvas.round(shape, radius, WHITE);
                canvas.round_frame(shape, radius, self.s(2).max(1), BLACK);
                let style = self.look.text(32);
                let side = if icon.is_some() { self.s(40) } else { 0 };
                let gap = if icon.is_some() { self.s(10) } else { 0 };
                let words = self.width_of(label, style).min(a.w - side - gap);
                let x = cx - (words + side + gap) / 2;
                if let Some(icon) = icon {
                    self.icon(canvas, *icon, side, x, cy);
                }
                self.line(canvas, label, style, x + side + gap, cy, words + 1);
            }
            Kind::Plain {
                label,
                bold,
                centred,
            } => {
                let mut style = self.look.text(if *centred { 44 } else { 40 });
                if *bold {
                    style = style.bold();
                }
                let pad = self.s(if *centred { 20 } else { 40 });
                let width = self.width_of(label, style).min(a.w - 2 * pad);
                let x = if *centred { cx - width / 2 } else { a.x + pad };
                self.line(canvas, label, style, x, cy, width + 1);
            }
            Kind::Quick {
                icon,
                label,
                on,
                faint,
            } => {
                let radius = self.s(54);
                let middle = a.y + radius;
                canvas.disc(cx, middle, radius, BLACK);
                if !on {
                    canvas.disc(cx, middle, radius - self.s(3).max(1), WHITE);
                }
                let side = self.s(56);
                let ink = match (on, faint) {
                    (true, _) => WHITE,
                    (_, true) => MID,
                    _ => BLACK,
                };
                self.icons
                    .draw_in(canvas, *icon, cx - side / 2, middle - side / 2, side, ink);
                let mut style = self.look.text(32);
                if *on {
                    style = style.bold();
                }
                let width = self.width_of(label, style).min(a.w);
                let y = a.y + self.s(134);
                self.line(canvas, label, style, cx - width / 2, y, width + 1);
            }
            Kind::Handle { up } => self.handle(canvas, cx, cy, self.s(110), *up),
            Kind::ScrollBar { thumb } => {
                let (top, end) = (a.y + thumb.0, a.y + thumb.1);
                let half = a.w as f32 / 2.0;
                // The whole way, and on it the thumb.
                for (from, to, grey) in [(a.y, a.bottom(), PALE), (top, end, BLACK)] {
                    let bar = Rect::new(a.x, from, a.w, to - from);
                    canvas.hard(bar, grey, |x, y| {
                        let middle = y.max(from as f32 + half).min(to as f32 - half);
                        (x - a.x as f32 - half).hypot(y - middle) <= half
                    });
                }
            }
            Kind::Arrow { up, on, .. } => {
                let look = self.look;
                let unit = |v: f32| v * look.dpi as f32 / 300.0;
                let (x, y) = (cx as f32, cy as f32);
                let (half, high) = (unit(13.0), unit(9.0));
                let (tip, base) = if *up {
                    (y - high, y + high)
                } else {
                    (y + high, y - high)
                };
                let corners = [(x, tip), (x + half, base), (x - half, base)];
                let outline = (!*on).then_some(unit(3.0).max(1.5));
                canvas.triangle(corners, unit(3.0).max(1.0), outline);
            }
            Kind::Field {
                text,
                start,
                cursor,
                ..
            } => {
                // Black and white only, so that typing can use the fast mode.
                canvas.set_hard(true);
                let style = self.look.text(40);
                let line = self.fonts.single(text, style);
                let base = Fonts::middle(&line, cy as f32, style);
                self.fonts
                    .draw(canvas, &line, (a.x + start) as f32, base, style);
                let thick = self.s(4).max(1);
                if *cursor != NO_CURSOR {
                    let x = (a.x + cursor - thick / 2).clamp(a.x, a.right() - thick);
                    canvas.fill(Rect::new(x, cy - self.s(26), thick, self.s(52)), BLACK);
                }
                canvas.set_hard(false);
            }
            Kind::Rich {
                flat,
                range,
                px,
                bold,
                rtl,
            } => {
                let mut style = self.look.text(*px);
                if *bold {
                    style = style.bold();
                }
                let line = self
                    .fonts
                    .flat_line(&flat.text, &flat.spans, range.clone(), style);
                let x = if *rtl {
                    a.right() as f32 - line.width
                } else {
                    a.x as f32
                };
                let base = Fonts::middle(&line, cy as f32, style);
                self.fonts.draw(canvas, &line, x, base, style);
            }
            Kind::Tinted(icon, side, ink) => {
                let (x, y) = (cx - side / 2, cy - side / 2);
                self.icons.draw_in(canvas, *icon, x, y, *side, *ink);
            }
            Kind::Position { at, chapters, rtl } => {
                // Measured from the end where the book begins.
                let from = |offset: i32, wide: i32| {
                    if *rtl {
                        a.right() - offset - wide
                    } else {
                        a.x + offset
                    }
                };
                let high = self.s(12);
                let top = cy - high / 2;
                canvas.fill(Rect::new(a.x, top, a.w, high), PALE);
                let along = |p: u16, over: i32| (i32::from(p) * over + 500) / 1000;
                if let Some(at) = at {
                    let done = along(*at, a.w);
                    canvas.fill(Rect::new(from(0, done), top, done, high), BLACK);
                }
                if chapters.len() <= 40 {
                    let gap = self.s(4).max(1);
                    for &start in chapters.iter().filter(|&&c| c > 0 && c < 1000) {
                        let x = from(along(start, a.w) - gap / 2, gap);
                        canvas.fill(Rect::new(x, top, gap, high), WHITE);
                    }
                }
                if let Some(at) = at {
                    let (wide, tall) = (self.s(18), self.s(52));
                    let x = from(along(*at, a.w - wide), wide);
                    let block = Rect::new(x, cy - tall / 2, wide, tall);
                    canvas.round(block, self.s(5), BLACK);
                }
            }
            Kind::Tab => {
                canvas.set_hard(true);
                let radius = self.s(24);
                let thick = self.s(2).max(1);
                canvas.fill(a, WHITE);
                // The lower corners fall outside and are cut off.
                let shape = Rect::new(a.x, a.y, a.w, a.h + radius + thick);
                canvas.round_frame(shape, radius, thick, BLACK);
                canvas.set_hard(false);
                let (half, deep) = (self.s(16), self.s(8));
                let width = self.s(5).max(2) as f32;
                let y = (cy - deep) as f32;
                let tip = (cx as f32, (cy + deep) as f32);
                let chevron = [((cx - half) as f32, y), tip, ((cx + half) as f32, y)];
                self.icons.line(canvas, &chevron, width);
            }
            Kind::Chip(label) => {
                let pill = Rect::new(a.x, a.y + self.s(12), a.w, a.h - self.s(24));
                canvas.round_frame(pill, pill.h / 2, border, BLACK);
                let style = self.look.text(34);
                // A long label is cut, with room left beside it.
                let width = self.width_of(label, style).min(a.w - 2 * self.s(17));
                self.line(canvas, label, style, cx - width / 2, cy, width + 1);
            }
            Kind::Chosen(label) => {
                let pill = Rect::new(a.x, a.y + self.s(12), a.w, a.h - self.s(24));
                canvas.round(pill, pill.h / 2, BLACK);
                let style = self.look.text(34).bold().ink(WHITE);
                let width = self.width_of(label, style).min(a.w - 2 * border);
                self.line(canvas, label, style, cx - width / 2, cy, width + 1);
            }
            Kind::Mark(mark) => crate::marks::draw(canvas, self.look, a, *mark),
            Kind::Stack => crate::marks::folder(canvas, self.look, a),
            Kind::Stars(halves) => {
                let side = a.h.min(a.w / 5);
                for i in 0..5 {
                    let icon = match halves.saturating_sub(2 * i) {
                        0 => &icons::STAR,
                        1 => &icons::STAR_HALF,
                        _ => &icons::STAR_FULL,
                    };
                    let x = a.x + i32::from(i) * side;
                    self.icon(canvas, Icon(icon), side, x, cy);
                }
            }
            Kind::Key {
                label,
                icon,
                small,
                dark,
            } => {
                canvas.set_hard(true);
                let radius = self.s(14);
                canvas.round(a, radius, if *dark { BLACK } else { WHITE });
                canvas.round_frame(a, radius, self.s(2).max(1), BLACK);
                let ink = if *dark { WHITE } else { BLACK };
                let mut style = self.look.text(if *small { 34 } else { 44 }).ink(ink);
                if *dark {
                    style = style.bold();
                }
                let side = match icon {
                    Some(_) if label.is_empty() => self.s(56),
                    Some(_) => self.s(40),
                    None => 0,
                };
                let gap = if side > 0 && !label.is_empty() {
                    self.s(10)
                } else {
                    0
                };
                let width = if label.is_empty() {
                    0
                } else {
                    self.width_of(label, style)
                        .min(a.w - 2 * border - side - gap)
                };
                let x = cx - (side + gap + width) / 2;
                if let Some(icon) = icon {
                    self.icons
                        .draw_in(canvas, *icon, x, cy - side / 2, side, ink);
                }
                if !label.is_empty() {
                    self.line(canvas, label, style, x + side + gap, cy, width + 1);
                }
                canvas.set_hard(false);
            }
            Kind::Cover(index) => {
                if let Some(grey) = data.picture(Picture::Cover(*index), a.w as usize, a.h as usize)
                {
                    canvas.image(a.x, a.y, a.w as u32, grey);
                } else {
                    let side = self.s(64);
                    self.icon(canvas, Icon(&icons::CLOSEDBOOK), side, cx - side / 2, cy);
                }
                canvas.round_frame(a, self.s(8), border, BLACK);
            }
            Kind::Excerpt {
                text,
                strong,
                place,
            } => self.excerpt(canvas, a, text, strong.clone(), place),
            Kind::Credit {
                name,
                line,
                address,
            } => self.credit(canvas, a, name, line, address),
            Kind::Note { text, centred } => {
                let style = self.look.text(32).ink(DARK);
                let shaped = self.fonts.wrap(text, style, a.w as f32, 3);
                self.block(canvas, &shaped, style, a, 1.35 * style.px, *centred);
            }
            Kind::Sample(language, i) => {
                let which = Picture::FontSample(*language, *i);
                if let Some(grey) = data.picture(which, a.w as usize, a.h as usize) {
                    canvas.image(a.x, a.y, a.w as u32, grey);
                }
            }
            Kind::Art => art(canvas, a),
            Kind::ReadingLine(line) => self.reading_line(canvas, a, line),
        }
    }

    fn credit(&mut self, canvas: &mut Canvas, a: Rect, name: &str, line: &str, address: &str) {
        let cy = a.y + a.h / 2;
        let bold = self.look.text(32).bold();
        let width = self.width_of(name, bold);
        self.line(canvas, name, bold, a.x, cy, width);
        let grey = self.look.text(28).ink(DARK);
        let x = a.x + width + self.s(18);
        let width = self.width_of(line, grey).min(a.right() - x);
        self.line(canvas, line, grey, x, cy, width);
        let small = self.look.text(22).ink(DARK);
        let wide = self.width_of(address, small);
        if wide <= a.right() - x - width - self.s(24) {
            self.line(canvas, address, small, a.right() - wide, cy, wide);
        }
    }

    fn handle(&mut self, canvas: &mut Canvas, cx: i32, cy: i32, width: i32, up: bool) {
        let (cx, cy) = (cx as f32, cy as f32);
        let half = width as f32 / 2.0 - self.s(3) as f32;
        let rise = width as f32 / 10.0 - self.s(2) as f32;
        let tip = if up { -rise } else { rise };
        let points = [(cx - half, cy - tip), (cx, cy + tip), (cx + half, cy - tip)];
        self.icons.line(canvas, &points, self.s(5).max(2) as f32);
    }

    fn status(&mut self, canvas: &mut Canvas, a: Rect, status: &StatusBar) {
        let style = self.look.text(32);
        let cy = a.y + a.h / 2;
        let pad = self.s(if status.date.is_some() { 50 } else { 40 });
        match &status.date {
            Some(date) => {
                let bold = style.bold();
                let width = self.width_of(&status.time, bold);
                self.line(canvas, &status.time, bold, a.x + pad, cy, width + 1);
                let space = self.s(8);
                let rest = format!("· {date}");
                let x = a.x + pad + width + space;
                self.line(canvas, &rest, style, x, cy, a.w * 2 / 3 - width);
            }
            None => {
                self.line(canvas, &status.time, style, a.x + pad, cy, a.w / 3);
                let y = a.y + self.s(34) + self.s(7);
                self.handle(canvas, a.x + a.w / 2, y, self.s(64), false);
            }
        }
        // The line at home has the larger signs of the design. They are placed
        // by what they paint, not by their boxes: the battery ends at the
        // page's margin, the number stands close before it, and Wi-Fi apart.
        let side = self.s(if status.date.is_some() { 48 } else { 56 });
        let right = a.right() - self.s(60);
        // Where the digits have their middle.
        let level = cy - (style.px / 24.0).round() as i32;
        // Wi-Fi no taller than the battery.
        let tall = icons::ink(icons::battery(100, false), side).h;
        let wifi = side * tall / icons::ink(Icon(&icons::WIFI), side).h.max(1);
        // Every state of Wi-Fi is put where the whole sign would be.
        let arcs = icons::ink(Icon(&icons::WIFI), wifi);
        let put_wifi = |b: &mut Self, canvas: &mut Canvas, end: i32| {
            let y = level - arcs.y - arcs.h / 2;
            b.icons
                .draw(canvas, status.wifi, end - arcs.x - arcs.w, y, wifi);
        };
        // Where the battery is not known, Wi-Fi takes its place.
        if status.battery.is_empty() {
            put_wifi(self, canvas, right);
            return;
        }
        // All levels of the battery have the case of the full one.
        let case = icons::ink(icons::battery(100, false), side);
        let start = right - case.w;
        self.icons.draw(
            canvas,
            status.battery_icon,
            start - case.x,
            level - case.y - case.h / 2,
            side,
        );
        let width = self.width_of(&status.battery, style);
        let x = start - self.s(7) - width;
        self.line(canvas, &status.battery, style, x, cy, width + 1);
        put_wifi(self, canvas, x - self.s(30));
    }

    /// Two lines of running text with some words in bold, from the side its
    /// language starts on.
    fn excerpt(
        &mut self,
        canvas: &mut Canvas,
        a: Rect,
        text: &str,
        strong: Range<usize>,
        place: &str,
    ) {
        let style = self.look.text(36);
        let spans = [(strong.start, 0), (strong.end, BOLD), (text.len(), 0)];
        let mut lines = self.fonts.wrap_flat(text, &spans, style, a.w as f32);
        // Bold words further on are brought into the two lines.
        lines.truncate(2);
        let each = 1.35 * style.px;
        let mut y = (a.y + self.s(ABOVE)) as f32;
        for line in &lines {
            let height = line_height(line, each);
            let x = if line.rtl {
                a.right() as f32 - line.width
            } else {
                a.x as f32
            };
            let base = Fonts::middle(line, y + height / 2.0, style);
            self.fonts.draw(canvas, line, x, base, style);
            y += height;
        }
        // Right after the words, however many lines they took.
        let small = self.look.text(32).ink(DARK);
        let shaped = self.fonts.wrap(place, small, a.w as f32, 1);
        let under = y as i32 + self.s(BETWEEN);
        let area = Rect::new(a.x, under, a.w, a.bottom() - under);
        let tall = height_of(&shaped, 1.35 * small.px).ceil() as i32;
        let area = Rect::new(area.x, area.y, area.w, tall.min(area.h.max(0)));
        self.block(canvas, &shaped, small, area, 1.35 * small.px, false);
    }

    fn row(&mut self, canvas: &mut Canvas, a: Rect, row: &Row) {
        let rule = if row.rule { self.s(4).max(1) } else { 0 };
        canvas.fill(Rect::new(a.x, a.bottom() - rule, a.w, rule), PALE);
        let text = row_text(self.look, self.fonts, row, a.w);
        let cy = a.y + (a.h - rule) / 2;
        let mut right = a.right();
        if row.chevron {
            let side = self.s(40);
            right -= side;
            self.icon(canvas, Icon(&icons::NEXTP), side, right, cy);
            right -= self.s(28);
        }
        match row.tail {
            Tail::None => {}
            Tail::Lock => {
                let side = self.s(44);
                right -= side;
                self.icon(canvas, Icon(&icons::LOCK), side, right, cy);
                right -= self.s(28);
            }
            Tail::Switch(on) => {
                right -= self.s(128);
                self.switch(canvas, right, cy, on);
                right -= self.s(28);
            }
            Tail::Radio(on) => {
                let side = self.s(52);
                right -= side;
                let ring = Rect::new(right, cy - side / 2, side, side);
                let thick = if on { self.s(17) } else { self.s(4).max(1) };
                canvas.round_frame(ring, side / 2, thick, BLACK);
                right -= self.s(28);
            }
        }
        if let Some(line) = &text.value {
            let mut style = self.look.text(38);
            if row.quiet {
                style = self.look.text(32).ink(DARK);
            }
            let x = if row.rtl {
                a.x as f32
            } else {
                right as f32 - line.width
            };
            let base = Fonts::middle(line, cy as f32, style);
            self.fonts.draw(canvas, line, x, base, style);
        }
        if let Some(icon) = row.icon {
            self.icon(canvas, icon, self.s(64), a.x, cy);
        }
        let mut title_style = self.look.text(40);
        if row.bold {
            title_style = title_style.bold();
        }
        let mut sub_style = self.look.text(32);
        if row.quiet {
            sub_style = sub_style.ink(DARK);
        }
        if row.off {
            title_style = title_style.ink(MID);
            sub_style = sub_style.ink(MID);
        }
        let total = text.title_height + text.sub_height;
        let top = (cy as f32 - total / 2.0).round() as i32;
        if row.rtl {
            let mut y = top as f32;
            let lines = text.title.iter().map(|l| (l, title_style, 1.35));
            let under = text.sub.iter().map(|l| (l, sub_style, 1.3));
            for (line, style, spacing) in lines.chain(under) {
                let height = line_height(line, spacing * style.px);
                let base = Fonts::middle(line, y + height / 2.0, style);
                let x = a.right() as f32 - line.width;
                self.fonts.draw(canvas, line, x, base, style);
                y += height;
            }
            return;
        }
        let x = a.x + text.text_x;
        let title = Rect::new(x, top, right - x, text.title_height.round() as i32);
        self.block(
            canvas,
            &text.title,
            title_style,
            title,
            1.35 * title_style.px,
            false,
        );
        let sub = Rect::new(x, title.bottom(), right - x, text.sub_height.round() as i32);
        self.block(canvas, &text.sub, sub_style, sub, 1.3 * sub_style.px, false);
    }

    fn switch(&mut self, canvas: &mut Canvas, x: i32, cy: i32, on: bool) {
        let (w, h, knob) = (self.s(128), self.s(68), self.s(52));
        let edge = self.s(4).max(1);
        let track = Rect::new(x, cy - h / 2, w, h);
        canvas.round(track, h / 2, if on { BLACK } else { WHITE });
        canvas.round_frame(track, h / 2, edge, BLACK);
        let inset = (h - knob) / 2;
        let left = if on { x + w - inset - knob } else { x + inset };
        let circle = Rect::new(left, track.y + inset, knob, knob);
        if on {
            canvas.round(circle, knob / 2, WHITE);
        } else {
            canvas.round(circle, knob / 2, PALE);
            canvas.round_frame(circle, knob / 2, edge, BLACK);
        }
    }

    /// Icons and values only: the share read at the right end, the rest from the
    /// left, over a full-width bar.
    fn reading_line(&mut self, canvas: &mut Canvas, a: Rect, line: &ReadingLine) {
        let plain = self.look.text(22);
        let mut parts: Vec<Figure> = Vec::new();
        let mut put = |icon, text, style| parts.push(Figure { icon, text, style });
        if let Some(clock) = &line.clock {
            put(Some(Icon(&icons::TINY_CLOCK)), clock.clone(), plain);
        }
        if let Some(chapter) = &line.chapter {
            put(Some(Icon(&icons::TINY_PAGE)), chapter.clone(), plain);
        }
        if let Some(book) = &line.book {
            put(Some(Icon(&icons::TINY_BOOK)), book.clone(), plain);
        }
        if let Some(battery) = line.battery {
            let icon = icons::small_battery(battery);
            put(Some(icon), format!("{battery}%"), plain);
        }
        let (side, gap, between) = (self.s(24), self.s(8), self.s(36));
        let cy = a.bottom() - self.s(19) - side / 2;
        let inset = line.inset.max(self.s(40));
        let mut end = a.right() - inset;
        // The share read stands alone at the right.
        if let Some(percent) = line.percent {
            let text = format!("{percent}%");
            let width = self.width_of(&text, plain.bold());
            self.line(canvas, &text, plain.bold(), end - width, cy, width);
            end -= width + between;
        }
        let mut x = a.x + inset;
        for figure in &parts {
            let icon = figure.icon.map_or(0, |_| side + gap);
            let room = end - x - icon;
            if room <= 0 {
                break;
            }
            if let Some(shape) = figure.icon {
                self.icon(canvas, shape, side, x, cy);
            }
            // Cut with an ellipsis where the room ends.
            let width = self.width_of(&figure.text, figure.style).min(room);
            self.line(canvas, &figure.text, figure.style, x + icon, cy, width);
            x += icon + width + between;
        }
        if let Some(percent) = line.bar {
            let height = self.s(8).max(2);
            let y = a.bottom() - height;
            canvas.fill(Rect::new(a.x, y, a.w, height), PALE);
            let done = (i64::from(a.w) * percent.clamp(0, 100) / 100) as i32;
            let done = done.max(a.w * 3 / 200);
            canvas.fill(Rect::new(a.x, y, done, height), BLACK);
        }
    }
}

/// The drawing, shrunk to the area by averaging, in a frame with slightly
/// rounded corners.
fn art(canvas: &mut Canvas, a: Rect) {
    let side = drawing::DRAWING_SIDE;
    let (w, h) = (a.w.max(1) as usize, a.h.max(1) as usize);
    let radius = a.w.min(a.h) * 11 / 100;
    // Nothing of the picture shows outside the corners.
    let inside = |x: i32, y: i32| {
        let dx = (radius - x).max(x - (a.w - 1 - radius)).max(0);
        let dy = (radius - y).max(y - (a.h - 1 - radius)).max(0);
        dx * dx + dy * dy <= radius * radius
    };
    for y in 0..h {
        let (y0, y1) = (y * side / h, ((y + 1) * side / h).max(y * side / h + 1));
        for x in 0..w {
            let (x0, x1) = (x * side / w, ((x + 1) * side / w).max(x * side / w + 1));
            let mut sum = 0;
            for row in y0..y1 {
                let line = &drawing::DRAWING[row * side + x0..row * side + x1];
                sum += line.iter().map(|&p| usize::from(p)).sum::<usize>();
            }
            let grey = (sum / ((x1 - x0) * (y1 - y0))) as u8;
            if inside(x as i32, y as i32) {
                canvas.blend(a.x + x as i32, a.y + y as i32, grey, 255);
            }
        }
    }
    // As thick against the drawing as its own lines.
    canvas.round_frame(a, radius, (a.w * 7 / 400).max(1), BLACK);
}

/// The part of a [`Kind::RowButton`]'s area that shows.
pub fn row_button_box(look: Look, area: Rect, width: i32) -> Rect {
    let tall = look.s(60).min(area.h);
    let width = width.min(area.w);
    Rect::new(
        area.x + (area.w - width) / 2,
        area.y + (area.h - tall) / 2,
        width,
        tall,
    )
}

/// A row button whose visible right edge is at `right`, in a row from `top`
/// that is `height` high. Give it its act.
pub fn row_button(
    look: Look,
    fonts: &mut Fonts,
    label: &str,
    icon: Option<Icon>,
    (right, top, height): (i32, i32, i32),
) -> Node {
    let words = fonts.single(label, look.text(32)).width.ceil() as i32;
    let picture = icon.map_or(0, |_| look.s(40 + 10));
    let width = (words + picture + 2 * look.s(22)).max(look.s(90));
    let area = Rect::new(right - width, top, width, height);
    let kind = Kind::RowButton {
        label: label.into(),
        icon,
        width,
    };
    Node::new(area, kind)
}
