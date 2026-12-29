//! Links and notes: what a tap on a mark opens, the card with a note or a web
//! address, and the way back after a jump.

use kashkol_engine::{Document, Link, Target, section_of};
use ui::canvas::{BLACK, PALE, WHITE};
use ui::icons::{self, Icon};
use ui::rich::{self, Paragraph};
use ui::widgets::{Act as Touch, Kind, Node, corner};

use super::words::overlay::{ours, render, screen_size, theirs};
use crate::canvas::{Canvas, Rect};
use crate::layout::ScreenMetrics;
use crate::screens::Context;

/// Page turns after a jump before the way back is taken off the screen.
const BACK_PAGES: u32 = 6;
/// Jumps that can be gone back from.
const BACK_JUMPS: usize = 20;

pub const BROKEN: &str = "This link does not lead anywhere.";

/// What following links needs of an open book. A book that answers no links
/// keeps the defaults.
pub trait Linked {
    fn links(&self, _page: u32) -> Vec<Link> {
        Vec::new()
    }

    fn follow(&self, _link: &Link) -> Option<Target> {
        None
    }
}

impl Linked for Document {
    fn links(&self, page: u32) -> Vec<Link> {
        Document::links(self, page)
    }

    fn follow(&self, link: &Link) -> Option<Target> {
        Document::follow(self, link)
    }
}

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
    /// The places jumped from, the latest last
    back: Vec<String>,
    /// Pages turned since the last jump
    turned: u32,
    /// The card as last drawn, its button and what scrolls it
    drawn: Rect,
    button: Option<Rect>,
    /// Where a touch scrolls the text, and to which line
    scrolls: Vec<(Rect, usize)>,
    /// The card opened, closed or changed and is to be refreshed
    changed: bool,
    damage: Vec<Rect>,
}

/// The link under a finger at `(x, y)`: the nearest one within `pad`, or
/// within `near` of it where the finger is within `edge` of a side of the
/// screen, as taps there turn pages.
pub fn hit(links: &[Link], x: i32, y: i32, width: i32, metrics: &ScreenMetrics) -> Option<usize> {
    let s = |v| metrics.scale(v);
    let edge = x < s(110) || x >= width - s(110);
    let pad = if edge { s(6) } else { s(34) };
    links
        .iter()
        .enumerate()
        .filter_map(|(i, link)| {
            let off = link
                .boxes
                .iter()
                .map(|b| {
                    let dx = (b.x - x).max(x - (b.x + b.width - 1)).max(0);
                    let dy = (b.y - y).max(y - (b.y + b.height - 1)).max(0);
                    (dx.max(dy), dx + dy)
                })
                .min()?;
            (off.0 <= pad).then_some((off, i))
        })
        .min()
        .map(|(_, i)| i)
}

/// A web or mail address, or anything else with a scheme.
fn external(href: &str) -> bool {
    href.split_once(':').is_some_and(|(scheme, _)| {
        scheme.len() > 1
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
    })
}

/// The touch area of the way back, and of its cross, on the status line.
fn way_back(metrics: &ScreenMetrics) -> (Rect, Rect) {
    let s = |v| metrics.scale(v);
    let top = metrics.screen.height - s(110);
    (
        Rect::new(0, top, s(280), s(110)),
        Rect::new(s(280), top, s(140), s(110)),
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
            self.turned = 0;
            self.back.pop().map(Act::Return)
        } else if cross.contains(x, y) {
            self.back.clear();
            let high = metrics.scale(56);
            let line = Rect::new(0, metrics.screen.height - high, metrics.screen.width, high);
            self.damage.push(line);
            Some(Act::Forget)
        } else {
            None
        }
    }

    fn tap_card(&mut self, x: i32, y: i32, metrics: &ScreenMetrics) -> Act {
        let close = Rect::new(
            self.drawn.w - metrics.scale(140),
            self.drawn.y,
            metrics.scale(140),
            metrics.scale(116),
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
        match book.follow(&link) {
            Some(Target::Found {
                note: Some(text),
                place,
                ..
            }) => {
                self.open(LinkCard::Note { to: place }, &text);
                Act::Redraw
            }
            Some(Target::Found { place, .. }) => {
                self.close();
                Act::Go(place)
            }
            Some(Target::Missing { likely_note })
                if part.is_some() && section_of(&link.href).is_some_and(|n| Some(n) != part) =>
            {
                if likely_note {
                    self.open(LinkCard::Waiting { link }, "Looking for the note…");
                    Act::Redraw
                } else {
                    Act::Go(link.href)
                }
            }
            _ => {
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

    /// A jump was made from `from`. Jumping to where the last jump came from,
    /// as a note's link back does, is going back.
    pub fn jumped(&mut self, from: String, is_here: impl FnOnce(&str) -> bool) {
        self.turned = 0;
        if self.back.last().is_some_and(|last| is_here(last)) {
            self.back.pop();
            return;
        }
        if self.back.len() >= BACK_JUMPS {
            self.back.remove(0);
        }
        self.back.push(from);
    }

    /// A page was turned or chosen: the card goes, and in time the way back.
    pub fn page_changed(&mut self) {
        self.close();
        self.damage.clear();
        self.turned += 1;
        if self.turned > BACK_PAGES {
            self.back.clear();
        }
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
        let top = metrics.screen.height - s(56);
        let pill = Rect::new(s(24), top, s(300), s(48));
        let frame = Kind::Box {
            radius: s(corner::BOX),
            border: s(3).max(1),
            ink: BLACK,
        };
        let arrow = Rect::new(pill.x + s(12), pill.y, s(48), pill.h);
        let word = Rect::new(
            arrow.x + arrow.w,
            pill.y,
            back.w - arrow.x - arrow.w,
            pill.h,
        );
        let line = Rect::new(back.w, pill.y + s(8), s(3).max(1), pill.h - s(16));
        let cross = Rect::new(
            line.x + line.w,
            pill.y,
            pill.x + pill.w - line.x - line.w,
            pill.h,
        );
        let text = Kind::Text {
            text: "Back".into(),
            px: 34,
            bold: true,
            centred: true,
            lines: 1,
        };
        let nodes = vec![
            Node::new(theirs(pill), frame),
            Node::new(theirs(arrow), Kind::Icon(Icon(&icons::PREVP), s(34))),
            Node::new(theirs(word), text),
            Node::new(theirs(line), Kind::Fill(PALE)),
            Node::new(theirs(cross), Kind::Icon(Icon(&icons::CLOSE), s(34))),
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
        let border = s(4).max(1);
        // With some room between the line and the text.
        let pad = s(20);
        let head = border + s(112) + border + pad;
        let foot = if button.is_some() { s(150) } else { s(30) };
        let most = s(900) - head - foot;
        let (paragraphs, counts, top) = (&self.text, &mut self.counts, &mut self.top);
        let long = &mut self.long;
        let mut nodes = Vec::new();
        let (mut area, mut pressed) = (Rect::default(), None);
        let mut scrolled = Vec::new();
        render(canvas, context, |fonts| {
            // As wide as the button, but for a note with a scroll bar.
            let mut lay = |wide, counts: &mut Vec<u16>, top| {
                let (blocks, _) =
                    rich::window_large(screen, fonts, paragraphs, s(60), wide, counts, top, most);
                let text: i32 = blocks.iter().map(|b| b.height).sum();
                (blocks, text)
            };
            if !*long && lay(width - s(120), counts, *top).1 > most {
                *long = true;
                counts.clear();
            }
            let room = if *long { s(160) } else { s(120) };
            let (blocks, text) = lay(width - room, counts, *top);
            let body = text.clamp(s(150), most);
            area = Rect::new(0, height - head - body - foot, width, head + body + foot);
            let at = |y, high| Rect::new(0, y, width, high);
            nodes.push(Node::new(theirs(area), Kind::Fill(WHITE)));
            nodes.push(Node::new(theirs(at(area.y, border)), Kind::Fill(BLACK)));
            let name = Kind::Text {
                text: title.into(),
                px: 40,
                bold: true,
                centred: false,
                lines: 1,
            };
            let name_area = Rect::new(s(60), area.y + border, width - s(200), s(112));
            nodes.push(Node::new(theirs(name_area), name));
            let cross = Rect::new(width - s(112), area.y + border, s(112), s(112));
            let icon = Kind::Icon(Icon(&icons::CLOSE), s(56));
            nodes.push(Node::new(theirs(cross), icon));
            nodes.push(Node::new(
                theirs(at(area.y + head - pad - border, border)),
                Kind::Fill(PALE),
            ));
            let inside = theirs(at(area.y + head, body));
            ui::scroll::lay(screen, inside, blocks, top, &mut nodes);
            if let Some(label) = button {
                let place = Rect::new(s(60), height - s(130), width - s(120), s(100));
                let kind = Kind::Button {
                    label: label.into(),
                    filled: false,
                    icon: None,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::ScreenShape;

    fn link(x: i32, y: i32) -> Link {
        Link {
            href: "#a".into(),
            place: String::new(),
            boxes: vec![kashkol_engine::Rect {
                x,
                y,
                width: 20,
                height: 30,
            }],
        }
    }

    #[test]
    fn a_small_mark_is_hit_from_near_by_but_not_at_the_edge() {
        let metrics = ScreenMetrics::compute(ScreenShape::PW4);
        let links = [link(500, 600), link(560, 600), link(40, 900)];
        let at = |x, y| hit(&links, x, y, 1072, &metrics);
        assert_eq!(at(505, 610), Some(0));
        assert_eq!(at(480, 650), Some(0));
        assert_eq!(at(545, 610), Some(1), "the nearer of two");
        assert_eq!(at(505, 700), None);
        assert_eq!(at(45, 910), Some(2));
        assert_eq!(at(80, 910), None, "next to the edge the page turns");
    }

    #[test]
    fn only_an_address_with_a_scheme_leaves_the_book() {
        assert!(external("https://example.org/a"));
        assert!(external("mailto:someone@example.org"));
        assert!(!external("chapter%203.xhtml"));
        assert!(!external("#_doc_fragment_1_ a:b"));
    }
}
