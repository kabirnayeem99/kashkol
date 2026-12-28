//! The Aa sheet of a book of fixed pages: how much of a page fills the
//! screen. Such a page has no font or spacing to choose.

use std::any::Any;

use ui::canvas::{BLACK, Rect as Area, WHITE};
use ui::draw::Retained;
use ui::widgets::{Kind, Look, Node, Row, Tail};

use crate::canvas::{Canvas, Rect};
use crate::layout::Layout;
use crate::screens::nodes::{self, Build};
use crate::screens::pages::{FixedView, Paged};
use crate::screens::{Context, Outcome, Refresh, Screen};
use crate::text::Fonts;

/// The sheet's height, for 300 ppi.
const SHEET: i32 = 540;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tap {
    Width(bool),
    Trim,
    Rtl,
}

struct ViewSheet {
    view: FixedView,
    /// The page behind has still to be shown the new way.
    stale: bool,
    screen: Retained,
    taps: Vec<(Area, Tap)>,
}

impl ViewSheet {
    fn build(&self, layout: Layout) -> Build<Tap> {
        let key = layout.key;
        let look = Look::new(key.width, key.height, key.dpi);
        let top = key.height - look.s(SHEET);
        let mut b = Build::new(look, top);
        let white = Area::new(0, top, key.width, key.height - top);
        b.nodes.push(Node::new(white, Kind::Fill(WHITE)));
        b.fill(0, 0, 1072, 4, BLACK);
        b.text("Page view", (60, 30, 600, 100), 48, true, false);
        let on = Some(usize::from(self.view.by_width));
        b.segments(&["Whole page", "Page width"], on, 60, 160, 476);
        b.choose(2, |i| Tap::Width(i == 1));
        let mut row = Row::new("Cut white margins");
        row.tail = Tail::Switch(self.view.trim);
        b.row(row, 290, 60, 952, Tap::Trim);
        let mut row = Row::new("Right to left");
        row.tail = Tail::Switch(self.view.rtl);
        row.rule = false;
        b.row(row, 400, 60, 952, Tap::Rtl);
        b
    }

    fn render(&mut self, canvas: &mut Canvas, layout: Layout, fonts: &mut Fonts) -> Vec<Rect> {
        let built = self.build(layout);
        self.taps = built.taps;
        nodes::render(&mut self.screen, canvas, fonts, built.look, built.nodes)
    }
}

impl Screen for ViewSheet {
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        self.screen.forget();
        self.render(canvas, context.layout, context.fonts);
    }

    fn area(&self, layout: &Layout) -> Option<Rect> {
        let height = layout.scale(SHEET);
        Some(Rect::new(
            0,
            layout.key.height - height,
            layout.key.width,
            height,
        ))
    }

    fn update(&mut self, canvas: &mut Canvas, context: &mut Context) -> Vec<Rect> {
        self.render(canvas, context.layout, context.fonts)
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> Outcome {
        if let Some(area) = self.area(&context.layout)
            && y < area.y
        {
            return Outcome::Back;
        }
        let tap = self.taps.iter().rev().find(|(area, _)| area.contains(x, y));
        let Some(&(_, tap)) = tap else {
            return Outcome::Nothing;
        };
        match tap {
            Tap::Width(by_width) => self.view.by_width = by_width,
            Tap::Trim => self.view.trim = !self.view.trim,
            Tap::Rtl => self.view.rtl = !self.view.rtl,
        }
        // Drawn by the book's own thread; the page shows when the sheet goes.
        if let Some(book) = context.book.as_mut() {
            book.set_fixed_view(self.view);
            self.stale |= tap != Tap::Rtl;
        }
        Outcome::Update(Refresh::Partial)
    }

    /// The page behind is shown its new way as soon as it is drawn.
    fn event(&mut self, event: &dyn Any, context: &mut Context) -> Outcome {
        let ready = event.is::<Paged>() && context.book.as_mut().is_some_and(|b| b.page_ready());
        if ready && std::mem::take(&mut self.stale) {
            Outcome::Redraw(Refresh::Page)
        } else {
            Outcome::Nothing
        }
    }

    fn release(&mut self) {
        self.screen.forget();
    }
}

/// The sheet over the open book, for one of fixed pages.
pub(super) fn open(view: FixedView) -> Box<dyn Screen> {
    Box::new(ViewSheet {
        view,
        stale: false,
        screen: Retained::default(),
        taps: Vec::new(),
    })
}
