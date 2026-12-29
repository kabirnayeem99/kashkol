//! The Aa sheet of a book of fixed pages: how much of a page fills the
//! screen. Such a page has no font or spacing to choose.

use std::any::Any;

use ui::canvas::Rect as Area;
use ui::draw::Retained;
use ui::icons::{self, Icon};
use ui::size;
use ui::widgets::{Row, ScreenSize, Tail};

use crate::canvas::{Canvas, Rect};
use crate::device::refresh::Refresh;
use crate::layout::ScreenMetrics;
use crate::screens::nodes::{self, Build};
use crate::screens::pages::{BookPageFit, Paged};
use crate::screens::{Context, Screen, ScreenRequest};
use crate::text::Fonts;

/// The sheet's height, for 300 ppi.
const SHEET: i32 = 540;
/// From the sheet's top: the choice of how a page fills, and the two switches.
const FIT: i32 = 160;
const TRIM_ROW: i32 = 290;
const RTL_ROW: i32 = 400;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tap {
    Width(bool),
    Trim,
    Rtl,
}

struct ViewSheet {
    view: BookPageFit,
    /// The page behind has still to be shown the new way.
    stale: bool,
    screen: Retained,
    taps: Vec<(Area, Tap)>,
}

impl ViewSheet {
    fn build(&self, metrics: ScreenMetrics) -> Build<Tap> {
        let shape = metrics.screen;
        let screen = ScreenSize::new(shape.width, shape.height, shape.dpi);
        let mut b = Build::sheet(screen, SHEET);
        b.sheet_title("Page view");
        let on = Some(usize::from(self.view.by_width));
        let each = size::INSIDE / 2;
        b.segments(&["Whole page", "Page width"], on, size::MARGIN, FIT, each);
        b.choose(2, |i| Tap::Width(i == 1));
        b.last_icons(&[Icon(&icons::PAGE), Icon(&icons::WIDTH)]);
        let mut row = Row::new("Cut white margins");
        row.tail = Tail::Switch(self.view.trim);
        b.list_row(row, TRIM_ROW, Some(Tap::Trim));
        let mut row = Row::new("Right to left");
        row.tail = Tail::Switch(self.view.rtl);
        row.rule = false;
        b.list_row(row, RTL_ROW, Some(Tap::Rtl));
        b
    }

    fn render(
        &mut self,
        canvas: &mut Canvas,
        metrics: ScreenMetrics,
        fonts: &mut Fonts,
    ) -> Vec<Rect> {
        let built = self.build(metrics);
        self.taps = built.taps;
        nodes::render(&mut self.screen, canvas, fonts, built.screen, built.nodes)
    }
}

impl Screen for ViewSheet {
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        self.screen.forget();
        self.render(canvas, context.metrics, context.fonts);
    }

    fn area(&self, metrics: &ScreenMetrics) -> Option<Rect> {
        let height = metrics.scale(SHEET);
        Some(Rect::new(
            0,
            metrics.screen.height - height,
            metrics.screen.width,
            height,
        ))
    }

    fn update(&mut self, canvas: &mut Canvas, context: &mut Context) -> Vec<Rect> {
        self.render(canvas, context.metrics, context.fonts)
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> ScreenRequest {
        if let Some(area) = self.area(&context.metrics)
            && y < area.y
        {
            return ScreenRequest::Back;
        }
        let tap = self.taps.iter().rev().find(|(area, _)| area.contains(x, y));
        let Some(&(_, tap)) = tap else {
            return ScreenRequest::Nothing;
        };
        match tap {
            Tap::Width(by_width) => self.view.by_width = by_width,
            Tap::Trim => self.view.trim = !self.view.trim,
            Tap::Rtl => self.view.rtl = !self.view.rtl,
        }
        // Drawn by the book's own thread; the page shows when the sheet goes.
        if let Some(book) = context.book.as_mut() {
            book.set_page_fit(self.view);
            self.stale |= tap != Tap::Rtl;
        }
        ScreenRequest::Update(Refresh::Partial)
    }

    /// The page behind is shown its new way as soon as it is drawn.
    fn event(&mut self, event: &dyn Any, context: &mut Context) -> ScreenRequest {
        let ready = event.is::<Paged>() && context.book.as_mut().is_some_and(|b| b.page_ready());
        if ready && std::mem::take(&mut self.stale) {
            ScreenRequest::Redraw(Refresh::Page)
        } else {
            ScreenRequest::Nothing
        }
    }

    fn free_memory(&mut self) {
        self.screen.forget();
    }
}

/// The sheet over the open book, for one of fixed pages.
pub(super) fn open(view: BookPageFit) -> Box<dyn Screen> {
    Box::new(ViewSheet {
        view,
        stale: false,
        screen: Retained::default(),
        taps: Vec::new(),
    })
}
