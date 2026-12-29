//! Reading statistics: the four tabs, a day and a book. The figures are worked
//! out off the event loop; until they come, only the head is shown.

mod books;
mod charts;
mod pages;

use std::any::Any;
use std::path::PathBuf;

use reading_data::AppSettings;
use ui::canvas::{BLACK, WHITE};
use ui::draw::Retained;
use ui::icons::{self, Shape};
use ui::size::{self, text};
use ui::widgets::ScreenSize;

use self::books::{BOOKS_SHOWN, COVER_TOP, DAY_SHOWN, cover_size, rows_of};
use self::pages::square_at;
use crate::canvas::{Canvas, Rect};
use crate::device::refresh::Refresh;
use crate::goal;
use crate::layout::ScreenMetrics;
use crate::screens::nodes::{self, Build};
use crate::screens::{Context, Screen, ScreenRequest, draw_with_ui};
use crate::statistics::{BookRow, after};
use crate::statistics_views::{self, Figures, Found, View, ask, kept_covers};

pub(super) use crate::statistics_words::WEEKDAYS;

const TABS: [(View, &str, &Shape); 4] = [
    (View::Overview, "Overview", &icons::CHART),
    (View::Time, "Time", &icons::CLOCK),
    (View::Books, "Books", &icons::BOOKS),
    (View::Calendar(0), "Calendar", &icons::CALENDAR),
];
/// A day's number in its square.
const NUMBER_LEFT: i32 = 14;
const NUMBER_BASELINE: i32 = 46;
/// The middle of a label at the right of a heading, from the heading's top.
const LABEL_MIDDLE: i32 = 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tap {
    Back,
    Tab(View),
    Minutes(bool),
    Month(i32),
    Day(u8),
    Book(i64),
}

struct Page {
    view: View,
    figures: Option<Figures>,
    /// What each view showed, to show again at once while it is worked out
    /// anew.
    seen: Vec<(View, Figures)>,
    /// The week's chart shows minutes, not pages.
    minutes: bool,
    settings: AppSettings,
    screen: Retained,
    taps: Vec<(ui::canvas::Rect, Tap)>,
    /// The covers beside the book rows that are on the screen, in their order.
    covers: Vec<Vec<u8>>,
    /// The books among them that have to be looked into, by their row.
    unread: Vec<(usize, PathBuf)>,
}

type Sheet = Build<Tap>;

/// The rectangle round the pixels of `canvas` that differ from `old`.
fn changed(old: &[u8], canvas: &Canvas) -> Option<Rect> {
    let width = canvas.width as usize;
    let (mut left, mut right) = (width, 0);
    let (mut top, mut bottom) = (usize::MAX, 0);
    let rows = old.chunks(width).zip(canvas.pixels.chunks(width));
    for (y, (was, is)) in rows.enumerate() {
        let differs = |(a, b): (&u8, &u8)| a != b;
        let Some(first) = was.iter().zip(is).position(differs) else {
            continue;
        };
        let last = was.iter().zip(is).rposition(differs).unwrap_or(first);
        (left, right) = (left.min(first), right.max(last + 1));
        (top, bottom) = (top.min(y), y + 1);
    }
    (top < bottom).then(|| {
        let (w, h) = (right - left, bottom - top);
        Rect::new(left as i32, top as i32, w as i32, h as i32)
    })
}

impl Page {
    fn new(view: View, settings: &AppSettings) -> Page {
        Page {
            view,
            figures: None,
            seen: Vec::new(),
            minutes: false,
            settings: settings.clone(),
            screen: Retained::default(),
            taps: Vec::new(),
            covers: Vec::new(),
            unread: Vec::new(),
        }
    }

    /// The books whose rows are on the screen.
    fn listed(&self) -> &[BookRow] {
        let (books, most) = match &self.figures {
            Some(Figures::Books(books)) => (&books.books, BOOKS_SHOWN),
            Some(Figures::Day(day)) => (&day.books, DAY_SHOWN),
            _ => return &[],
        };
        &books[..books.len().min(most)]
    }

    /// Finds the covers of the rows shown among those kept. A book not yet
    /// looked into waits for idle time; one without a cover has a pattern.
    fn load_covers(&mut self, context: &mut Context) {
        let metrics = context.metrics;
        let size = cover_size(&metrics, rows_of(self.view, self.listed().len()));
        if self.covers.len() == self.listed().len() {
            return;
        }
        let sources = &context.shared.sources;
        let folders = (sources.data.as_deref(), sources.cache.as_deref());
        let found = kept_covers(self.listed(), size, context.covers, &metrics, folders);
        (self.covers, self.unread) = found;
    }

    /// Reads the cover of one more row.
    fn read_cover(&mut self, context: &mut Context) {
        let Some((row, path)) = self.unread.pop() else {
            return;
        };
        let size = cover_size(&context.metrics, rows_of(self.view, self.listed().len()));
        let cache = context.shared.sources.cache.as_deref();
        let book = self.listed().get(row);
        let cover = statistics_views::read_cover(&path, book, size, context.covers, cache);
        if let (Some(cover), Some(place)) = (cover, self.covers.get_mut(row)) {
            *place = cover;
        }
    }

    fn build(&self, metrics: ScreenMetrics) -> Sheet {
        let shape = metrics.screen;
        let screen = ScreenSize::new(shape.width, shape.height, shape.dpi);
        let mut b = pages::sheet(screen);
        pages::head(&mut b, self.view, self.figures.as_ref());
        if let Some(figures) = &self.figures {
            let goal = match figures {
                Figures::Overview(o) => goal::progress(&self.settings, o.today),
                _ => None,
            };
            let clock_24_hours = self.settings.clock_24_hours;
            pages::body(&mut b, figures, self.minutes, goal, clock_24_hours);
        }
        b
    }

    fn render(&mut self, canvas: &mut Canvas, context: &mut Context) -> Vec<Rect> {
        let built = self.build(context.metrics);
        self.taps = built.taps;
        let screen = built.screen;
        // Covers, day numbers and labels are drawn over the nodes, which know
        // nothing of them: all is painted again, and what differs is shown.
        let old = canvas.pixels.clone();
        self.screen.forget();
        nodes::render(&mut self.screen, canvas, context.fonts, screen, built.nodes);
        let rows = rows_of(self.view, self.covers.len());
        let (width, height) = cover_size(&context.metrics, rows);
        for (i, cover) in self.covers.iter().enumerate() {
            let y = rows.top + rows.pitch * i as i32 + COVER_TOP;
            // Only the size the cover was made at.
            if cover.len() == width * height {
                canvas.image(screen.s(size::MARGIN), screen.s(y), width as u32, cover);
            }
        }
        self.draw_day_numbers(canvas, screen, context);
        self.draw_margin_labels(canvas, screen, context);
        changed(&old, canvas).into_iter().collect()
    }

    /// The days of the month over their squares: white where the square is
    /// dark.
    fn draw_day_numbers(&self, canvas: &mut Canvas, screen: ScreenSize, context: &mut Context) {
        let Some(Figures::Calendar(month)) = &self.figures else {
            return;
        };
        draw_with_ui(canvas, context.fonts, |canvas, fonts| {
            for (i, day) in month.days.iter().enumerate() {
                let (x, y) = square_at(month.blanks + i);
                let ink = if day.shade >= 2 { WHITE } else { BLACK };
                let style = screen.text(text::NOTE).ink(ink);
                let line = fonts.single(&(i + 1).to_string(), style);
                let baseline = screen.s(y + NUMBER_BASELINE) as f32;
                fonts.draw(
                    canvas,
                    &line,
                    screen.s(x + NUMBER_LEFT) as f32,
                    baseline,
                    style,
                );
            }
        });
    }

    /// What stands at the right of a heading ends at the margin.
    fn draw_margin_labels(&self, canvas: &mut Canvas, screen: ScreenSize, context: &mut Context) {
        let labels = match &self.figures {
            Some(Figures::Time(t)) => pages::time_labels(t),
            Some(Figures::Books(found)) => books::margin_labels(found),
            _ => return,
        };
        draw_with_ui(canvas, context.fonts, |canvas, fonts| {
            let style = screen.text(text::NOTE);
            for (words, top) in labels {
                let line = fonts.single(&words, style);
                let x = screen.s(size::PAGE - size::MARGIN) as f32 - line.width;
                let middle = screen.s(top + LABEL_MIDDLE) as f32;
                let baseline = ui::text::Fonts::middle(&line, middle, style);
                fonts.draw(canvas, &line, x, baseline, style);
            }
        });
    }

    /// Shows another tab or month, its figures to come.
    fn show(&mut self, view: View, context: &mut Context) -> ScreenRequest {
        if view == self.view {
            return ScreenRequest::Nothing;
        }
        // The month keeps its place until the next one is there.
        let kept = self.seen.iter().find(|s| s.0 == view);
        if let Some((_, figures)) = kept {
            self.figures = Some(figures.clone());
        } else if !self.view.keeps_figures(view) {
            self.figures = None;
        }
        self.covers = Vec::new();
        self.unread = Vec::new();
        self.view = view;
        ask(view, context.shared);
        ScreenRequest::Update(Refresh::Partial)
    }
}

impl Screen for Page {
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        self.load_covers(context);
        self.render(canvas, context);
    }

    fn update(&mut self, canvas: &mut Canvas, context: &mut Context) -> Vec<Rect> {
        self.load_covers(context);
        self.render(canvas, context)
    }

    fn has_idle_work(&self) -> bool {
        !self.unread.is_empty()
    }

    fn do_idle_work(&mut self, canvas: &mut Canvas, context: &mut Context) -> Vec<Rect> {
        self.read_cover(context);
        self.render(canvas, context)
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> ScreenRequest {
        let tap = self.taps.iter().rev().find(|(area, _)| area.contains(x, y));
        let Some(&(_, tap)) = tap else {
            return ScreenRequest::Nothing;
        };
        match tap {
            Tap::Back => ScreenRequest::Back,
            Tap::Tab(view) => self.show(view, context),
            Tap::Minutes(minutes) => {
                self.minutes = minutes;
                ScreenRequest::Update(Refresh::Partial)
            }
            Tap::Month(by) => match self.view {
                View::Calendar(back) => {
                    let back = back.saturating_add_signed(by);
                    self.show(View::Calendar(back), context)
                }
                _ => ScreenRequest::Nothing,
            },
            Tap::Day(number) => match &self.figures {
                Some(Figures::Calendar(c)) => {
                    let date = after(c.month, i64::from(number) - 1);
                    ask(View::Day(date), context.shared);
                    ScreenRequest::Push(Box::new(Page::new(
                        View::Day(date),
                        &context.shared.settings,
                    )))
                }
                _ => ScreenRequest::Nothing,
            },
            Tap::Book(id) => {
                ask(View::Book(id), context.shared);
                ScreenRequest::Push(Box::new(Page::new(
                    View::Book(id),
                    &context.shared.settings,
                )))
            }
        }
    }

    fn event(&mut self, event: &dyn Any, _context: &mut Context) -> ScreenRequest {
        match event.downcast_ref::<Found>() {
            Some(Found(view, figures)) if *view == self.view => match figures.take() {
                Some(figures) => {
                    self.seen.retain(|s| s.0 != self.view);
                    self.seen.push((self.view, figures.clone()));
                    self.figures = Some(figures);
                    self.covers = Vec::new();
                    self.unread = Vec::new();
                    ScreenRequest::Update(Refresh::Partial)
                }
                None => ScreenRequest::Nothing,
            },
            _ => ScreenRequest::Nothing,
        }
    }

    fn free_memory(&mut self) {
        self.screen.forget();
        self.seen = Vec::new();
        self.covers = Vec::new();
        self.unread = Vec::new();
    }
}

pub fn open(context: &mut Context) -> Option<Box<dyn Screen>> {
    ask(View::Overview, context.shared);
    Some(Box::new(Page::new(
        View::Overview,
        &context.shared.settings,
    )))
}
