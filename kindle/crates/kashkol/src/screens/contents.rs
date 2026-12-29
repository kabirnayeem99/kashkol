//! The open book's table of contents and bookmarks, as two tabs. In the
//! contents nested chapters are set in, and the one being read is in bold and
//! shown first. A tap goes there; a bookmark held is deleted after asking.

use kashkol_engine::Chapter;
use ui::canvas::{BLACK, Rect as Area};
use ui::draw::Retained;
use ui::widgets::{Kind, Node, Row, corner};

use crate::canvas::{Canvas, Rect};
use crate::layout::ScreenMetrics;
use crate::screens::bookmarks::{self, Bookmark};
use crate::screens::inbook::{self, List, UNDER_TABS};
use crate::screens::nodes::{self, Build};
use crate::screens::preparing;
use crate::screens::{Context, Refresh, STATUS, Screen, ScreenName, ScreenRequest, highlights};

/// How far a chapter inside another is set in, and how deep that goes.
const INSET: i32 = 50;
const DEEPEST: u32 = 5;

#[derive(Clone, Copy, Debug)]
enum Tap {
    Close,
    Tab(Tab),
    Highlights,
    Row(usize),
    Scroll(usize),
    Cancel,
    Delete,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
    Contents,
    Bookmarks,
}

/// Asks before a bookmark is deleted. Only its two buttons take taps.
fn question(b: &mut Build<Tap>) {
    b.taps.clear();
    let panel = Kind::Box {
        radius: b.screen.s(corner::BOX),
        border: b.screen.s(6).max(1),
        ink: BLACK,
    };
    let area = b.area(90, 534, 892, 380);
    b.nodes.push(Node::new(area, panel));
    b.text("Delete this bookmark?", (120, 594, 832, 70), 46, true, true);
    b.button("Cancel", false, (140, 764, 371), Tap::Cancel);
    b.button("Delete", true, (561, 764, 371), Tap::Delete);
}

struct Contents {
    title: String,
    rtl: bool,
    chapters: Vec<Chapter>,
    /// The one being read
    current: Option<usize>,
    /// The first one shown
    top: usize,
    tab: Tab,
    bookmarks: Vec<Bookmark>,
    /// The bookmark that is to be deleted if the reader says so
    asking: Option<usize>,
    screen: Retained,
    taps: Vec<(Area, Tap)>,
}

/// The entry being read on `page`: the last to start on it or before.
fn current(chapters: &[Chapter], page: u32) -> Option<usize> {
    chapters.iter().rposition(|c| c.page <= page)
}

impl Contents {
    fn list(&self) -> List {
        let (each, count) = match self.tab {
            Tab::Contents => (106, self.chapters.len()),
            Tab::Bookmarks => (150, self.bookmarks.len()),
        };
        List {
            from: UNDER_TABS,
            each,
            count,
        }
    }

    /// Where a chapter's or a bookmark's row leads.
    fn page_of(&self, context: &mut Context, i: usize) -> Option<u32> {
        match self.tab {
            Tab::Contents => self.chapters.get(i).map(|c| c.page),
            Tab::Bookmarks => {
                let place = &self.bookmarks.get(i)?.place;
                context.book.as_deref()?.page_of_place(place)
            }
        }
    }

    fn build(&mut self, context: &mut Context) -> Build<Tap> {
        let mut b = inbook::page(context, &self.title, Tap::Close);
        let tabs = [
            ("Contents", Tap::Tab(Tab::Contents)),
            ("Bookmarks", Tap::Tab(Tab::Bookmarks)),
            ("Highlights", Tap::Highlights),
        ];
        inbook::tabs(&mut b, &tabs, self.tab as usize);
        let list = self.list();
        if list.count == 0 {
            inbook::nothing(
                &mut b,
                match self.tab {
                    Tab::Contents => "This book has no table of contents.",
                    Tab::Bookmarks => "No bookmarks in this book yet.",
                },
            );
            return b;
        }
        let book = context.book.as_deref();
        let (chapters, bookmarks) = (&self.chapters, &self.bookmarks);
        let (tab, current, rtl) = (self.tab, self.current, self.rtl);
        let row = |i: usize| {
            let (mut row, inset) = match tab {
                Tab::Contents => {
                    let chapter = &chapters[i];
                    let mut row = Row::new(&chapter.title);
                    row.value = (chapter.page + 1).to_string();
                    row.bold = current == Some(i);
                    let depth = chapter.depth.clamp(1, DEEPEST) - 1;
                    (row, depth as i32 * INSET)
                }
                Tab::Bookmarks => {
                    let bookmark = &bookmarks[i];
                    // Finding a page is work, so only for those on screen.
                    let page = book.and_then(|b| b.page_of_place(&bookmark.place));
                    let page = page.map(|p| (p + 1).to_string());
                    let mut row = Row::new(&bookmark.chapter);
                    if row.title.is_empty() {
                        row.title = "Bookmark".into();
                    }
                    row.sub.clone_from(&bookmark.words);
                    row.value = page.unwrap_or_default();
                    (row, 0)
                }
            };
            row.one_line = true;
            row.rtl = rtl;
            (row, inset)
        };
        list.lay(&mut b, &mut self.top, row, Tap::Row, Tap::Scroll);
        if self.asking.is_some() {
            question(&mut b);
        }
        b
    }

    /// The first row when a tab is shown: in the contents a couple of the
    /// chapters before the one being read stay above it.
    fn start(&self, metrics: &ScreenMetrics) -> usize {
        let fit = self.list().fit(inbook::screen_size(metrics));
        match self.current {
            Some(c) if self.tab == Tab::Contents && c >= fit => c - 2.min(c),
            _ => 0,
        }
    }

    fn render(&mut self, canvas: &mut Canvas, context: &mut Context) -> Vec<Rect> {
        let built = self.build(context);
        self.taps = built.taps;
        nodes::render(
            &mut self.screen,
            canvas,
            context.fonts,
            built.screen,
            built.nodes,
        )
    }

    fn scroll(&mut self, to: usize) -> ScreenRequest {
        if to == self.top {
            return ScreenRequest::Nothing;
        }
        self.top = to;
        ScreenRequest::Update(Refresh::Partial)
    }
}

impl Screen for Contents {
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        self.screen.forget();
        self.render(canvas, context);
    }

    fn update(&mut self, canvas: &mut Canvas, context: &mut Context) -> Vec<Rect> {
        self.render(canvas, context)
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> ScreenRequest {
        if self.asking.is_none() && y < context.metrics.scale(STATUS) {
            return ScreenRequest::Open(ScreenName::QuickPanel);
        }
        let tap = self.taps.iter().rev().find(|(area, _)| area.contains(x, y));
        let Some(&(_, tap)) = tap else {
            return ScreenRequest::Nothing;
        };
        match tap {
            Tap::Close => ScreenRequest::Back,
            Tap::Highlights => {
                highlights::open(context).map_or(ScreenRequest::Nothing, ScreenRequest::Replace)
            }
            Tap::Tab(tab) if tab == self.tab => ScreenRequest::Nothing,
            Tap::Tab(tab) => {
                self.tab = tab;
                self.top = self.start(&context.metrics);
                ScreenRequest::Update(Refresh::Partial)
            }
            Tap::Row(i) => {
                let page = self.page_of(context, i);
                match (page, context.book.as_deref_mut()) {
                    (Some(page), Some(book)) => {
                        book.go_to(page);
                        ScreenRequest::Back
                    }
                    _ => ScreenRequest::Nothing,
                }
            }
            Tap::Scroll(to) => self.scroll(to),
            Tap::Cancel => {
                self.asking = None;
                ScreenRequest::Update(Refresh::Partial)
            }
            Tap::Delete => {
                let asked = self.asking.take().and_then(|i| self.bookmarks.get(i));
                let record = context.book.as_deref_mut().and_then(|b| b.record());
                if let (Some(bookmark), Some(record)) = (asked, record) {
                    record.remove_annotation(&bookmark.id);
                    // A save that fails is tried again when the book closes.
                    let _ = record.save();
                    self.bookmarks = bookmarks::all(record);
                }
                ScreenRequest::Update(Refresh::Partial)
            }
        }
    }

    fn hold(&mut self, x: i32, y: i32, _: &mut Context) -> ScreenRequest {
        if self.tab != Tab::Bookmarks || self.asking.is_some() {
            return ScreenRequest::Nothing;
        }
        let tap = self.taps.iter().rev().find(|(area, _)| area.contains(x, y));
        let Some(&(_, Tap::Row(i))) = tap else {
            return ScreenRequest::Nothing;
        };
        self.asking = Some(i);
        ScreenRequest::Update(Refresh::Partial)
    }

    fn swipe(&mut self, dy: i32, context: &mut Context) -> ScreenRequest {
        if self.asking.is_some() {
            return ScreenRequest::Nothing;
        }
        let screen = inbook::screen_size(&context.metrics);
        let to = self.list().turned(screen, self.top, dy < 0);
        self.scroll(to)
    }
}

pub fn open(context: &mut Context) -> Option<Box<dyn Screen>> {
    let metrics = context.metrics;
    let book = context.book.as_deref_mut()?;
    if let Some(screen) = preparing::instead(book) {
        return Some(screen);
    }
    let chapters = book.contents();
    let current = current(&chapters, book.page());
    let bookmarks = book.record().map(|s| bookmarks::all(s)).unwrap_or_default();
    let mut screen = Contents {
        title: crate::cover_cache::title(book.path()),
        rtl: inbook::right_to_left(book.language()),
        chapters,
        current,
        top: 0,
        tab: Tab::Contents,
        bookmarks,
        asking: None,
        screen: Retained::default(),
        taps: Vec::new(),
    };
    screen.top = screen.start(&metrics);
    Some(Box::new(screen))
}
