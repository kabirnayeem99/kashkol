//! The reading toolbar: the `ui` crate's bars at the top and bottom, over the
//! page, which stays as it is between them.

use crate::screens::reading::time_words;
use ui::draw::{Refresh as Ink, Retained};
use ui::icons;
use ui::reading::{self, Tap, Toolbar};
use ui::widgets::{Act, Kind, Node, ScreenSize, StatusBar};

use crate::canvas::{Canvas, Rect};
use crate::counted::NotePages;
use crate::layout::ScreenMetrics;
use crate::screens::settings::{battery, clock_and_date, now};
use crate::screens::{Context, draw_with_ui};

/// Languages written from the right.
pub(super) const RIGHT_TO_LEFT: [&str; 8] = ["ur", "urd", "ar", "ara", "fa", "fas", "he", "heb"];

/// Where the book is, as the toolbar shows it.
pub struct ToolbarState<'a> {
    pub language: &'a str,
    pub page: u32,
    pub pages: u32,
    /// Where each chapter starts, with its title, in order.
    pub chapters: &'a [(u32, String)],
    /// While only a chapter is laid out: whether there is one before and one
    /// after it. No page numbers are shown then.
    pub preparing: Option<(bool, bool)>,
    /// Whether this page has a bookmark; `None` if none can be kept.
    pub marked: Option<bool>,
    /// Seconds a page takes, once enough of the book has been timed.
    pub pace: Option<f64>,
    /// Fixed pages, which cannot be searched yet.
    pub fixed: bool,
    /// The pages that count neither as read nor as left to read.
    pub notes: &'a NotePages,
}

impl ToolbarState<'_> {
    fn chapter(&self) -> Option<usize> {
        self.chapters.iter().rposition(|c| c.0 <= self.page)
    }

    /// The start of the chapter before this one.
    pub fn previous(&self) -> Option<u32> {
        let start = self.chapters[self.chapter()?].0;
        self.chapters.iter().rev().map(|c| c.0).find(|&p| p < start)
    }

    /// The start of the chapter after this one.
    pub fn next(&self) -> Option<u32> {
        self.chapters.iter().map(|c| c.0).find(|&p| p > self.page)
    }

    /// The page at `permille` along the bar.
    pub fn page_at(&self, permille: u16) -> u32 {
        let last = u64::from(self.pages.saturating_sub(1));
        ((last * u64::from(permille.min(1000)) + 500) / 1000) as u32
    }

    fn permille(&self, page: u32) -> u16 {
        let last = u64::from(self.pages.saturating_sub(1).max(1));
        (u64::from(page) * 1000 / last).min(1000) as u16
    }

    fn shown(&self) -> Toolbar {
        let left = |pages: u32| {
            // In time where the pace is known, else in pages.
            if let Some(pace) = self.pace {
                return Some(time_words((f64::from(pages) * pace).round() as u64));
            }
            let s = if pages == 1 { "" } else { "s" };
            Some(format!("{pages} page{s}"))
        };
        let language = self.language.split(['-', '_']).next().unwrap_or_default();
        let rtl = RIGHT_TO_LEFT.contains(&language);
        if let Some((previous, next)) = self.preparing {
            return Toolbar {
                chapter: String::new(),
                rtl,
                previous,
                next,
                position: None,
                chapters: Vec::new(),
                page: None,
                percent: None,
                chapter_left: None,
                book_left: None,
            };
        }
        Toolbar {
            chapter: self
                .chapter()
                .map_or_else(String::new, |c| self.chapters[c].1.clone()),
            rtl,
            previous: self.previous().is_some(),
            next: self.next().is_some(),
            position: Some(self.permille(self.page)),
            chapters: self.chapters.iter().map(|c| self.permille(c.0)).collect(),
            page: Some((self.page + 1, self.pages)),
            percent: Some(self.notes.percent(self.page, self.pages)),
            chapter_left: left(
                self.next()
                    .unwrap_or(self.pages)
                    .saturating_sub(self.page + 1),
            ),
            book_left: left(self.notes.left(self.page, self.pages)),
        }
    }
}

fn screen_size(metrics: &ScreenMetrics) -> ScreenSize {
    let shape = metrics.screen;
    ScreenSize::new(shape.width, shape.height, shape.dpi)
}

/// The parts of the screen the two bars cover.
pub fn areas(metrics: &ScreenMetrics) -> [Rect; 2] {
    let screen = screen_size(metrics);
    let (top, bottom) = (screen.s(180), screen.s(310));
    [
        Rect::new(0, 0, screen.width, top),
        Rect::new(0, screen.height - bottom, screen.width, bottom),
    ]
}

/// What can be tapped on the toolbar as it was last drawn. The `ui` crate's
/// nodes cannot leave their thread, and a book is opened on another.
#[derive(Default)]
pub struct Targets {
    areas: Vec<(ui::canvas::Rect, Tap)>,
    rtl: bool,
}

impl Targets {
    fn of(nodes: &[Node], rtl: bool) -> Targets {
        let areas = nodes
            .iter()
            .filter_map(|node| match node.act {
                Some(Act::Reading(tap)) => Some((node.area, tap)),
                _ => None,
            })
            .collect();
        Targets { areas, rtl }
    }

    /// For a finger that came down on the position bar and was let go at `x`,
    /// perhaps beyond its end: the place to go to.
    pub fn slid(&self, from: (i32, i32), x: i32) -> Option<Tap> {
        let (area, _) = self
            .areas
            .iter()
            .find(|(area, tap)| matches!(tap, Tap::Seek(_)) && area.contains(from.0, from.1))?;
        self.hit(x.clamp(area.x, area.right() - 1), from.1)
    }

    pub fn hit(&self, x: i32, y: i32) -> Option<Tap> {
        let nodes: Vec<Node> = self
            .areas
            .iter()
            .map(|&(area, tap)| {
                let kind = match tap {
                    Tap::Seek(_) => Kind::Position {
                        at: None,
                        chapters: Vec::new().into(),
                        rtl: self.rtl,
                    },
                    _ => Kind::Hit,
                };
                Node::new(area, kind).act(Act::Reading(tap))
            })
            .collect();
        reading::hit(&nodes, x, y)
    }
}

/// Draws the toolbar over the page.
pub fn draw(canvas: &mut Canvas, context: &mut Context, state: &ToolbarState) -> Targets {
    let screen = screen_size(&context.metrics);
    let (time, date) = clock_and_date(now(), &context.shared.settings);
    let charge = battery();
    let (percent, charging) = charge.unwrap_or((0, false));
    let wifi = context.shared.wifi;
    let status = StatusBar {
        time,
        date: Some(date),
        wifi: icons::wifi(wifi, false, false, 3),
        battery: charge.map_or_else(String::new, |(p, _)| format!("{p}%")),
        battery_icon: icons::battery(i64::from(percent), charging),
    };
    let shown = state.shown();
    draw_with_ui(canvas, context.fonts, |canvas, fonts| {
        let mut nodes = reading::top(screen, status, state.marked == Some(true));
        // No button that would do nothing: without a record of the book there
        // is nowhere to keep a bookmark.
        if state.marked.is_none() {
            nodes.retain(|n| n.act != Some(Act::Reading(Tap::Bookmark)));
        }
        nodes.extend(reading::bottom(screen, fonts, &shown));
        // Those left of it close up.
        if state.fixed {
            nodes.retain(|n| n.act != Some(Act::Reading(Tap::Search)));
            let left = [Tap::Appearance, Tap::Contents].map(|t| Some(Act::Reading(t)));
            for node in nodes.iter_mut().filter(|n| left.contains(&n.act)) {
                node.area.x += screen.s(106);
            }
        }
        let targets = Targets::of(&nodes, shown.rtl);
        Retained::default().render(screen, canvas, fonts, &(), nodes, Ink::Normal);
        targets
    })
}

#[cfg(test)]
mod left_tests {
    use super::*;

    #[test]
    fn what_is_left_is_told_in_time_once_the_pace_is_known() {
        let chapters = [(0, "One".to_owned()), (10, "Two".to_owned())];
        let mut state = ToolbarState {
            language: "en",
            page: 4,
            pages: 100,
            chapters: &chapters,
            preparing: None,
            marked: None,
            pace: None,
            fixed: false,
            notes: &NotePages::default(),
        };
        assert_eq!(state.shown().chapter_left.as_deref(), Some("5 pages"));
        state.pace = Some(60.0);
        let shown = state.shown();
        assert_eq!(shown.chapter_left.as_deref(), Some("5m"));
        assert_eq!(shown.book_left.as_deref(), Some("1h 35m"));
    }
}
