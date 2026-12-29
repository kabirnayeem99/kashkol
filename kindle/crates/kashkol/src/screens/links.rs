//! Links and notes: what a tap on a mark opens, the card with a note or a web
//! address, and the way back after a jump.

use kashkol_engine::Link;
use ui::canvas::{BLACK, PALE, WHITE};
use ui::icons::{self, Icon};
use ui::parts::{TitleButton, sign, title_nodes};
use ui::rich::{self, Paragraph};
use ui::size::{self, height, text};
use ui::widgets::{Act as Touch, Kind, Node, corner};

use super::words::overlay::{ours, render, screen_size, theirs};
use crate::canvas::{Canvas, Rect};
use crate::layout::ScreenMetrics;
use crate::reader::link_following::Linked;
use crate::reader::link_following::{Opens, WayBack, external, hit, opens};
use crate::screens::Context;

pub const BROKEN: &str = "This link does not lead anywhere.";

/// The way back at the left of the status line, and its cross beside it.
const BACK_WIDE: i32 = 280;
const CROSS_WIDE: i32 = 140;
const WAY_HIGH: i32 = 110;
/// The pill of the way back, and the line under a page that holds it.
const LINE_HIGH: i32 = 56;
const PILL_LEFT: i32 = 24;
const PILL_WIDE: i32 = 300;
const PILL_HIGH: i32 = 48;
const PILL_LINE: i32 = 3;
const PILL_PAD: i32 = 12;
const PILL_GAP: i32 = 8;
/// The arrow and cross of the pill, and its word.
const PILL_ICON: i32 = 34;
/// The card: what closes it, the room round its text and under it.
const CARD_CLOSE: (i32, i32) = (140, 116);
const PAD: i32 = 20;
const FOOT_WITH_BUTTON: i32 = 150;
const FOOT_WITHOUT: i32 = 30;
/// The most the card takes, head and foot with it.
const CARD_MOST: i32 = 900;
/// The least height of its text.
const TEXT_LEAST: i32 = 150;
/// What the text leaves of the width, without a scroll bar and with one.
const BESIDE: i32 = 2 * size::MARGIN;
const BESIDE_BAR: i32 = 160;
/// The button under the text: its top above the foot and its height.
const BUTTON_UP: i32 = 130;
const BUTTON_HIGH: i32 = 100;

/// What the reading screen has to do after a touch.
#[derive(Debug, PartialEq, Eq)]
pub enum Act {
    /// Only what lies over the page changed.
    Redraw,
    /// Go to this place or link of the book, remembering where from.
    Go(String),
    /// Go back to this place.
    Return(String),
    /// The way back is not wanted any more.
    Forget,
    Copy(String),
    Toast(&'static str),
}

enum LinkCard {
    Note {
        to: String,
    },
    Web {
        url: String,
    },
    /// The note is in a part of the book that is not there yet
    Waiting {
        link: Link,
    },
    /// And that part will not come
    NotReady {
        link: Link,
    },
}

#[derive(Default)]
pub struct Links {
    card: Option<LinkCard>,
    text: Vec<Paragraph>,
    counts: Vec<u16>,
    top: usize,
    /// The note is longer than the card, so a scroll bar stands beside it
    long: bool,
    back: WayBack,
    /// The card as last drawn, its button and what scrolls it
    drawn: Rect,
    button: Option<Rect>,
    /// Where a touch scrolls the text, and to which line
    scrolls: Vec<(Rect, usize)>,
    /// The card opened, closed or changed and is to be refreshed
    changed: bool,
    damage: Vec<Rect>,
}

/// The touch area of the way back, and of its cross, on the status line.
fn way_back(metrics: &ScreenMetrics) -> (Rect, Rect) {
    let s = |v| metrics.scale(v);
    let top = metrics.screen.height - s(WAY_HIGH);
    (
        Rect::new(0, top, s(BACK_WIDE), s(WAY_HIGH)),
        Rect::new(s(BACK_WIDE), top, s(CROSS_WIDE), s(WAY_HIGH)),
    )
}

impl Links {
    /// Whether a card lies over the page.
    pub fn is_over(&self) -> bool {
        self.card.is_some()
    }

    /// The card's words, if a card is open. For the tests.
    pub fn card_text(&self) -> Option<String> {
        self.card.as_ref()?;
        let lines = self
            .text
            .iter()
            .map(|p| p.runs.iter().map(|r| r.text.as_str()).collect::<String>());
        Some(lines.collect::<Vec<_>>().join("\n"))
    }

    /// Whether the note on the card waits for the whole book.
    pub fn waiting(&self) -> bool {
        matches!(self.card, Some(LinkCard::Waiting { .. }))
    }

    /// Whether the way back is on the status line.
    pub fn has_back(&self) -> bool {
        !self.back.is_empty()
    }

    fn open(&mut self, card: LinkCard, text: &str) {
        self.card = Some(card);
        self.text = rich::plain(text);
        self.text
            .retain(|p| p.runs.iter().any(|r| !r.text.trim().is_empty()));
        self.counts.clear();
        self.top = 0;
        self.long = false;
        self.scrolls.clear();
        self.button = None;
        self.drawn = Rect::default();
        self.changed = true;
    }

    /// Takes the card off the page.
    pub fn close(&mut self) {
        if self.card.take().is_some() {
            self.damage.push(self.drawn);
            self.scrolls.clear();
            self.text.clear();
        }
    }

    /// A tap while the card is open, or on the way back. `None` leaves it to
    /// the page.
    pub fn tap_over(&mut self, x: i32, y: i32, metrics: &ScreenMetrics) -> Option<Act> {
        if self.card.is_some() {
            return Some(self.tap_card(x, y, metrics));
        }
        let (back, cross) = way_back(metrics);
        if self.back.is_empty() {
            None
        } else if back.contains(x, y) {
            self.back.pop().map(Act::Return)
        } else if cross.contains(x, y) {
            self.back.clear();
            let high = metrics.scale(LINE_HIGH);
            let line = Rect::new(0, metrics.screen.height - high, metrics.screen.width, high);
            self.damage.push(line);
            Some(Act::Forget)
        } else {
            None
        }
    }

    fn tap_card(&mut self, x: i32, y: i32, metrics: &ScreenMetrics) -> Act {
        let close = Rect::new(
            self.drawn.w - metrics.scale(CARD_CLOSE.0),
            self.drawn.y,
            metrics.scale(CARD_CLOSE.0),
            metrics.scale(CARD_CLOSE.1),
        );
        if !self.drawn.contains(x, y) || close.contains(x, y) {
            self.close();
            return Act::Redraw;
        }
        if self.button.is_some_and(|b| b.contains(x, y)) {
            let act = match &self.card {
                Some(LinkCard::Note { to }) => Act::Go(to.clone()),
                Some(LinkCard::NotReady { link }) => Act::Go(link.href.clone()),
                Some(LinkCard::Web { url }) => Act::Copy(url.clone()),
                _ => Act::Redraw,
            };
            self.close();
            return act;
        }
        let scroll = self
            .scrolls
            .iter()
            .find(|(a, _)| a.contains(x, y))
            .map(|&(_, to)| to);
        if let Some(to) = scroll {
            self.top = to;
            self.changed = true;
        }
        Act::Redraw
    }

    /// A swipe up (`forward`) or down over the card turns its text.
    pub fn swipe(&mut self, forward: bool) -> bool {
        let top = self.top;
        let to = self
            .scrolls
            .iter()
            .map(|&(_, to)| to)
            .find(|&to| to != top && (to > top) == forward);
        if let Some(to) = to {
            self.top = to;
            self.changed = true;
        }
        to.is_some()
    }

    /// A tap on the page: the link there, if there is one. `part` is the
    /// chapter's number while only one chapter is laid out.
    #[allow(clippy::too_many_arguments)]
    pub fn tap_page(
        &mut self,
        book: &dyn Linked,
        page: u32,
        part: Option<usize>,
        x: i32,
        y: i32,
        metrics: &ScreenMetrics,
    ) -> Option<Act> {
        let mut links = book.links(page);
        let at = hit(&links, x, y, metrics.screen.width, metrics)?;
        let link = links.swap_remove(at);
        if external(&link.href) {
            let url = link.href.clone();
            self.open(LinkCard::Web { url: url.clone() }, &url);
            return Some(Act::Redraw);
        }
        Some(self.answer(book, link, part))
    }

    fn answer(&mut self, book: &dyn Linked, link: Link, part: Option<usize>) -> Act {
        match opens(book, link, part) {
            Opens::Note { place, text } => {
                self.open(LinkCard::Note { to: place }, &text);
                Act::Redraw
            }
            Opens::Place(place) => {
                self.close();
                Act::Go(place)
            }
            Opens::Later(link) => {
                self.open(LinkCard::Waiting { link }, "Looking for the note…");
                Act::Redraw
            }
            Opens::Nothing => {
                self.close();
                Act::Toast(BROKEN)
            }
        }
    }

    /// The whole book is there now: the note that was waited for.
    pub fn resolve(&mut self, book: &dyn Linked) -> Option<Act> {
        if !self.waiting() {
            return None;
        }
        let Some(LinkCard::Waiting { link }) = self.card.take() else {
            return None;
        };
        self.damage.push(self.drawn);
        Some(self.answer(book, link, None))
    }

    /// The whole book will not come: says so.
    pub fn give_up(&mut self) {
        if let Some(LinkCard::Waiting { link }) = &self.card {
            let link = link.clone();
            self.damage.push(self.drawn);
            self.open(
                LinkCard::NotReady { link },
                "This note is in another part of the book, which is not ready yet.",
            );
        }
    }

    /// A jump was made from `from`; see [`WayBack::jumped`].
    pub fn jumped(&mut self, from: String, is_here: impl FnOnce(&str) -> bool) {
        self.back.jumped(from, is_here);
    }

    /// A page was turned or chosen: the card goes, and in time the way back.
    pub fn page_changed(&mut self) {
        self.close();
        self.damage.clear();
        self.back.page_turned();
    }

    pub fn take_damage(&mut self) -> Vec<Rect> {
        std::mem::take(&mut self.damage)
    }

    /// Draws the way back on the status line, which leaves its left end free.
    pub fn draw_back(&self, canvas: &mut Canvas, context: &mut Context) {
        if self.back.is_empty() {
            return;
        }
        let metrics = context.metrics;
        let s = |v| metrics.scale(v);
        let (back, _) = way_back(&metrics);
        let top = metrics.screen.height - s(LINE_HIGH);
        let pill = Rect::new(s(PILL_LEFT), top, s(PILL_WIDE), s(PILL_HIGH));
        let frame = Kind::Box {
            radius: s(corner::BOX),
            border: s(PILL_LINE).max(1),
            ink: BLACK,
        };
        let arrow = Rect::new(pill.x + s(PILL_PAD), pill.y, s(PILL_HIGH), pill.h);
        let word = Rect::new(
            arrow.x + arrow.w,
            pill.y,
            back.w - arrow.x - arrow.w,
            pill.h,
        );
        let line = Rect::new(
            back.w,
            pill.y + s(PILL_GAP),
            s(PILL_LINE).max(1),
            pill.h - s(2 * PILL_GAP),
        );
        let cross = Rect::new(
            line.x + line.w,
            pill.y,
            pill.x + pill.w - line.x - line.w,
            pill.h,
        );
        let text = Kind::Text {
            text: "Back".into(),
            px: text::CHIP,
            bold: true,
            centred: true,
            lines: 1,
        };
        let nodes = vec![
            Node::new(theirs(pill), frame),
            Node::new(theirs(arrow), Kind::Icon(Icon(&icons::PREVP), s(PILL_ICON))),
            Node::new(theirs(word), text),
            Node::new(theirs(line), Kind::Fill(PALE)),
            Node::new(theirs(cross), Kind::Icon(Icon(&icons::CLOSE), s(PILL_ICON))),
        ];
        render(canvas, context, |_| nodes);
    }

    /// Draws the card over the page.
    pub fn draw_card(&mut self, canvas: &mut Canvas, context: &mut Context) {
        let Some(card) = &self.card else {
            return;
        };
        let (title, button) = match card {
            LinkCard::Note { .. } => ("Note", Some("Go to note")),
            LinkCard::Web { .. } => ("Web address", Some("Copy")),
            LinkCard::Waiting { .. } => ("Note", None),
            LinkCard::NotReady { .. } => ("Note", Some("Go to note")),
        };
        let metrics = context.metrics;
        let screen = screen_size(&metrics);
        let (width, height) = (metrics.screen.width, metrics.screen.height);
        let s = |v| metrics.scale(v);
        let border = s(size::line::RULE).max(1);
        // With some room between the line and the text.
        let pad = s(PAD);
        let head = border + s(height::TITLE_BAR) + border + pad;
        let foot = if button.is_some() {
            s(FOOT_WITH_BUTTON)
        } else {
            s(FOOT_WITHOUT)
        };
        let most = s(CARD_MOST) - head - foot;
        let (paragraphs, counts, top) = (&self.text, &mut self.counts, &mut self.top);
        let long = &mut self.long;
        let mut nodes = Vec::new();
        let (mut area, mut pressed) = (Rect::default(), None);
        let mut scrolled = Vec::new();
        render(canvas, context, |fonts| {
            // As wide as the button, but for a note with a scroll bar.
            let mut lay = |wide, counts: &mut Vec<u16>, top| {
                let (blocks, _) = {
                    let left = s(size::MARGIN);
                    rich::window_large(screen, fonts, paragraphs, left, wide, counts, top, most)
                };
                let text: i32 = blocks.iter().map(|b| b.height).sum();
                (blocks, text)
            };
            if !*long && lay(width - s(BESIDE), counts, *top).1 > most {
                *long = true;
                counts.clear();
            }
            let room = if *long { s(BESIDE_BAR) } else { s(BESIDE) };
            let (blocks, text) = lay(width - room, counts, *top);
            let body = text.clamp(s(TEXT_LEAST), most);
            area = Rect::new(0, height - head - body - foot, width, head + body + foot);
            let at = |y, high| Rect::new(0, y, width, high);
            nodes.push(Node::new(theirs(area), Kind::Fill(WHITE)));
            nodes.push(Node::new(theirs(at(area.y, border)), Kind::Fill(BLACK)));
            let close = Some(TitleButton::Close);
            let (cross, name) = title_nodes(screen, area.y + border, title, close, 0);
            nodes.extend(cross.into_iter().chain([name]));
            nodes.push(Node::new(
                theirs(at(area.y + head - pad - border, border)),
                Kind::Fill(PALE),
            ));
            let inside = theirs(at(area.y + head, body));
            ui::scroll::lay(screen, inside, blocks, top, &mut nodes);
            if let Some(label) = button {
                let place = Rect::new(
                    s(size::MARGIN),
                    height - s(BUTTON_UP),
                    width - s(BESIDE),
                    s(BUTTON_HIGH),
                );
                let kind = Kind::Button {
                    label: label.into(),
                    filled: false,
                    icon: sign(label).or(Some(Icon(&icons::NOTE))),
                };
                nodes.push(Node::new(theirs(place), kind));
                pressed = Some(place);
            }
            let scrolls = nodes.iter().filter_map(|n| match n.act {
                Some(Touch::Scroll { to, .. }) => Some((ours(n.area), to)),
                _ => None,
            });
            scrolled.extend(scrolls);
            std::mem::take(&mut nodes)
        });
        if std::mem::take(&mut self.changed) {
            // Both what it covered and what it covers now.
            self.damage.push(if self.drawn.h > area.h {
                self.drawn
            } else {
                area
            });
        }
        self.drawn = area;
        self.button = pressed;
        self.scrolls = scrolled;
    }
}
