//! What following a link of a page means: which link a finger means, what
//! it opens, and the places to go back to.

use kashkol_engine::{Document, Link, Target, section_of};

use crate::layout::ScreenMetrics;

/// Page turns after a jump before the way back is taken off the screen.
const BACK_PAGES: u32 = 6;
/// Jumps that can be gone back from.
const BACK_JUMPS: usize = 20;
/// Within this many design pixels of a side of the screen, a tap turns pages,
/// so a link there is only hit from very near.
const EDGE: i32 = 110;
const NEAR_AT_EDGE: i32 = 6;
/// How far from a link a finger still means it.
const NEAR: i32 = 34;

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

/// The link under a finger at `(x, y)`: the nearest one within `pad`, or
/// within `near` of it where the finger is within `edge` of a side of the
/// screen, as taps there turn pages.
pub(crate) fn hit(
    links: &[Link],
    x: i32,
    y: i32,
    width: i32,
    metrics: &ScreenMetrics,
) -> Option<usize> {
    let s = |v| metrics.scale(v);
    let edge = x < s(EDGE) || x >= width - s(EDGE);
    let pad = if edge { s(NEAR_AT_EDGE) } else { s(NEAR) };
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
pub(crate) fn external(href: &str) -> bool {
    href.split_once(':').is_some_and(|(scheme, _)| {
        scheme.len() > 1
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
    })
}

/// What tapping a link of the book opens.
pub(crate) enum Opens {
    /// A note, to be read on a card; `place` is where it stands.
    Note { place: String, text: String },
    /// Another place of the book.
    Place(String),
    /// A note in a part of the book that is not laid out yet.
    Later(Link),
    /// The link leads nowhere.
    Nothing,
}

/// What `link` opens. `part` is the chapter's number while only one chapter is
/// laid out.
pub(crate) fn opens(book: &dyn Linked, link: Link, part: Option<usize>) -> Opens {
    match book.follow(&link) {
        Some(Target::Found {
            note: Some(text),
            place,
            ..
        }) => Opens::Note { place, text },
        Some(Target::Found { place, .. }) => Opens::Place(place),
        Some(Target::Missing { likely_note })
            if part.is_some() && section_of(&link.href).is_some_and(|n| Some(n) != part) =>
        {
            if likely_note {
                Opens::Later(link)
            } else {
                Opens::Place(link.href)
            }
        }
        _ => Opens::Nothing,
    }
}

/// The places jumped from, while the way back to them is offered.
#[derive(Default)]
pub(crate) struct WayBack {
    /// The latest last.
    places: Vec<String>,
    /// Pages turned since the last jump
    turned: u32,
}

impl WayBack {
    pub(crate) fn is_empty(&self) -> bool {
        self.places.is_empty()
    }

    /// The place to go back to, which is then forgotten.
    pub(crate) fn pop(&mut self) -> Option<String> {
        self.turned = 0;
        self.places.pop()
    }

    pub(crate) fn clear(&mut self) {
        self.places.clear();
    }

    /// A jump was made from `from`. Jumping to where the last jump came from,
    /// as a note's link back does, is going back.
    pub(crate) fn jumped(&mut self, from: String, is_here: impl FnOnce(&str) -> bool) {
        self.turned = 0;
        if self.places.last().is_some_and(|last| is_here(last)) {
            self.places.pop();
            return;
        }
        if self.places.len() >= BACK_JUMPS {
            self.places.remove(0);
        }
        self.places.push(from);
    }

    /// A page was turned or chosen: in time the way back is taken off.
    pub(crate) fn page_turned(&mut self) {
        self.turned += 1;
        if self.turned > BACK_PAGES {
            self.places.clear();
        }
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

    #[test]
    fn the_way_back_goes_after_a_few_pages_and_a_link_back_uses_it_up() {
        let mut way = WayBack::default();
        way.jumped("a".into(), |_| false);
        way.jumped("b".into(), |last| last == "a");
        assert!(way.is_empty());
        way.jumped("a".into(), |_| false);
        for _ in 0..BACK_PAGES {
            way.page_turned();
        }
        assert!(!way.is_empty());
        way.page_turned();
        assert!(way.is_empty());
    }
}
